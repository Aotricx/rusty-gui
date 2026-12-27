//! Input belongs to the displayed revision and uses its logical coordinates.
#[path = "common/finger.rs"]
mod finger;
use rusty_gui::{
    AccessAction,
    platform::{headless::HeadlessHost, portable::TouchFeel},
    prelude::*,
    scene::ImageData,
};

fn frame(theme: &Theme) -> DocumentFrame {
    let mut view = DocumentFrame::new("Survey").with_fallback("Map of the north shore");
    view.set_frame(
        4,
        ImageData::from_solid(800, 400, theme.palette.surface).into(),
        Size::new(400., 200.),
    );
    view.set_selection(Some(Rect::new(100., 50., 200., 100.)));
    view.set_cursor(CursorIcon::Text);
    view
}

#[test]
fn resized_selection_and_drag_use_the_same_mapping_even_past_an_edge() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(560, false), (320, true), (390, true)] {
            let mut h = HeadlessHost::new(frame(&theme), theme.clone(), width, 460, 2., compact);
            h.width = 640;
            h.layout();
            h.width = width;
            let tree = h.accessibility_tree();
            let node = tree.find_by_name("Survey").unwrap();
            assert_eq!(node.description.as_deref(), Some("Map of the north shore"));
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let r = h.widget.frame_bounds();
            let s = h.widget.selection_bounds().unwrap();
            assert!((s.width - r.width / 2.).abs() < 0.01);
            assert!(
                (s.center().x - r.center().x).abs() < 0.01
                    && (s.center().y - r.center().y).abs() < 0.01
            );
            assert_eq!(
                h.dispatch(&Event::PointerMove(s.center())).cursor,
                Some(CursorIcon::Text)
            );
            h.widget.take_input();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            h.dispatch(&Event::PointerDown {
                pos: s.center(),
                button,
                modifiers,
            });
            let outside = Point::new(r.right() + 10., r.center().y);
            h.dispatch(&Event::PointerMove(outside));
            h.dispatch(&Event::PointerUp {
                pos: outside,
                button,
                modifiers,
            });
            let events = std::iter::from_fn(|| h.widget.take_input()).collect::<Vec<_>>();
            assert!(events.iter().all(|e| e.revision == 4));
            assert!(events.iter().any(
                |e| matches!(e.event,Event::PointerDown{pos,..} if (pos.x-200.).abs()<0.01 && (pos.y-100.).abs()<0.01)
            ));
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e.event,Event::PointerUp{pos,..} if pos.x>400.))
            );
        }
    }
}

#[test]
fn wheel_returns_unconsumed_distance_and_tab_leaves() {
    let theme = Theme::default_light();
    let mut h =
        HeadlessHost::new(frame(&theme), theme, 400, 300, 2., false).with_padding(Insets::all(0.));
    h.layout();
    h.widget.set_metrics(90., 100.);
    let event = Event::Scroll {
        pos: h.widget.frame_bounds().center(),
        delta_x: 0.,
        delta_y: 30.,
        modifiers: Modifiers::default(),
    };
    assert!(h.dispatch(&event).handled);
    let input = h.widget.take_input().unwrap();
    assert_eq!(input.residual_y, 20.);
    assert!(matches!(input.event, Event::Scroll { delta_y: 10., .. }));
    assert!(!h.dispatch(&event).handled);
    h.perform_accessibility_action(h.widget.id(), &AccessAction::Focus);
    h.press_key(Key::ArrowDown);
    assert!(!h.press_key(Key::Tab).handled);
    let events = std::iter::from_fn(|| h.widget.take_input()).collect::<Vec<_>>();
    assert!(events.iter().any(|e| matches!(
        e.event,
        Event::KeyDown {
            key: Key::ArrowDown,
            ..
        }
    )));
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::KeyDown { key: Key::Tab, .. }))
    );
}

#[test]
fn a_lost_source_cancels_touch_and_ignores_stale_focus() {
    let mut f = finger::Finger::new(frame(&Theme::default_dark()), TouchFeel::Ios);
    let pos = f.app.host.widget.frame_bounds().center();
    f.tap(pos.x, pos.y);
    let h = &mut f.app.host;
    assert!(
        std::iter::from_fn(|| h.widget.take_input())
            .any(|e| matches!(e.event, Event::PointerUp { .. }))
    );
    h.dispatch(&Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.widget.set_failed("Preview unavailable");
    h.layout();
    assert!(!h.press_key(Key::Enter).handled);
    assert!(h.widget.selection_bounds().is_none());
    assert!(matches!(
        h.widget.take_input().unwrap().event,
        Event::FocusLost
    ));
    assert!(h.widget.take_input().is_none());
    assert!(
        h.accessibility_tree()
            .find_by_name("Survey")
            .unwrap()
            .description
            .as_ref()
            .unwrap()
            .contains("Preview unavailable")
    );
}
