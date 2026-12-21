//! Pointer events carry a millisecond timestamp and a pointer kind (mouse, touch, pen).

use rusty_gui::input::{PointerInfo, PointerKind, pointer_info, with_pointer_info};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

#[derive(Default)]
struct Recorder {
    id: Option<WidgetId>,
    seen: Vec<(Event, Option<PointerInfo>)>,
}

impl Widget for Recorder {
    fn id(&self) -> WidgetId {
        WidgetId::from_raw(4242)
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(100.0, 40.0))
    }
    fn layout(&mut self, b: Rect, _: &UiContext<'_>) -> LayoutNode {
        let _ = self.id;
        LayoutNode::new(self.id(), "Recorder", WidgetRole::Surface, b)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> EventResponse {
        self.seen.push((event.clone(), event.pointer_info()));
        EventResponse::HANDLED_REPAINT
    }
}

fn host() -> HeadlessHost<Recorder> {
    HeadlessHost::new(
        Recorder::default(),
        Theme::default_dark(),
        200,
        100,
        1.0,
        false,
    )
}

fn down(x: f32) -> Event {
    Event::PointerDown {
        pos: Point::new(x, 10.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn existing_event_constructors_are_unchanged() {
    // Source compatibility: the original variants and patterns keep compiling.
    let e = Event::PointerMove(Point::new(1.0, 2.0));
    assert!(matches!(e, Event::PointerMove(p) if p.x == 1.0));
    let e = down(3.0);
    assert!(matches!(
        e,
        Event::PointerDown { pos, button: MouseButton::Left, .. } if pos.x == 3.0
    ));
}

#[test]
fn host_supplied_timestamp_and_kind_reach_the_widget() {
    let mut host = host();
    let touch = PointerInfo::new(1_000, PointerKind::Touch);
    host.dispatch_pointer(&down(10.0), touch);
    host.dispatch_pointer(
        &Event::PointerMove(Point::new(60.0, 10.0)),
        PointerInfo::new(1_050, PointerKind::Touch),
    );
    host.dispatch_pointer(
        &Event::PointerUp {
            pos: Point::new(110.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        PointerInfo::new(1_100, PointerKind::Pen),
    );
    let infos: Vec<_> = host.widget.seen.iter().map(|(_, i)| *i).collect();
    assert_eq!(
        infos,
        [
            Some(PointerInfo::new(1_000, PointerKind::Touch)),
            Some(PointerInfo::new(1_050, PointerKind::Touch)),
            Some(PointerInfo::new(1_100, PointerKind::Pen)),
        ]
    );
}

#[test]
fn swipe_velocity_can_be_computed_from_timestamps() {
    let mut host = host();
    let samples = [(0.0, 0u64), (50.0, 100), (150.0, 200)];
    for (x, t) in samples {
        host.dispatch_pointer(
            &Event::PointerMove(Point::new(x, 10.0)),
            PointerInfo::new(t, PointerKind::Touch),
        );
    }
    let pts: Vec<(f32, u64)> = host
        .widget
        .seen
        .iter()
        .filter_map(|(e, i)| Some((e.pointer_position()?.x, i.as_ref()?.time_ms)))
        .collect();
    let v = (pts[2].0 - pts[0].0) / (pts[2].1 - pts[0].1) as f32; // px per ms
    assert!((v - 0.75).abs() < 1e-6);
}

#[test]
fn plain_dispatch_defaults_to_mouse_with_a_monotonic_clock() {
    let mut host = host();
    host.dispatch(&down(10.0));
    std::thread::sleep(std::time::Duration::from_millis(5));
    host.dispatch(&down(11.0));
    let infos: Vec<_> = host
        .widget
        .seen
        .iter()
        .map(|(_, i)| i.expect("pointer events always carry info"))
        .collect();
    assert!(infos.iter().all(|i| i.kind == PointerKind::Mouse));
    assert!(infos[1].time_ms >= infos[0].time_ms + 4);
}

#[test]
fn non_pointer_events_have_no_info_and_scopes_restore() {
    let mut host = host();
    host.dispatch(&Event::FocusGained);
    assert_eq!(host.widget.seen[0].1, None);
    assert!(Event::Tick { dt_ms: 1.0 }.pointer_info().is_none());

    let outer = PointerInfo::new(7, PointerKind::Pen);
    with_pointer_info(outer, || {
        assert_eq!(pointer_info(), outer);
        with_pointer_info(PointerInfo::new(9, PointerKind::Touch), || {
            assert_eq!(pointer_info().time_ms, 9);
        });
        assert_eq!(pointer_info(), outer, "inner scope restores the outer one");
    });
    assert_ne!(pointer_info().time_ms, 7);
}

#[test]
fn every_pointer_addressed_event_exposes_info() {
    let mut host = host();
    let info = PointerInfo::new(5, PointerKind::Touch);
    let events = [
        Event::PointerMove(Point::new(1.0, 1.0)),
        down(1.0),
        Event::MultiClick {
            pos: Point::new(1.0, 1.0),
            button: MouseButton::Left,
            count: 2,
            modifiers: Modifiers::default(),
        },
        Event::Scroll {
            pos: Point::new(1.0, 1.0),
            delta_x: 0.0,
            delta_y: 3.0,
            modifiers: Modifiers::default(),
        },
        Event::ContextMenu {
            pos: Point::new(1.0, 1.0),
        },
    ];
    for e in &events {
        host.dispatch_pointer(e, info);
    }
    assert!(host.widget.seen.iter().all(|(_, i)| *i == Some(info)));
}

#[test]
fn pointer_kind_helpers() {
    assert!(PointerKind::Mouse.is_mouse());
    assert!(!PointerKind::Touch.is_mouse());
    assert!(PointerKind::Pen.is_direct() && PointerKind::Touch.is_direct());
    assert!(!PointerKind::Mouse.is_direct());
    assert_eq!(PointerKind::default(), PointerKind::Mouse);
}
