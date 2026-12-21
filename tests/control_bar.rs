//! Desktop control bar interactions, semantics and responsive geometry.
use ControlAction as A;
use ControlState as S;
use rusty_gui::{platform::headless::HeadlessHost, *};

fn bar(width: u32) -> HeadlessHost<ControlBar> {
    HeadlessHost::new(
        ControlBar::new(),
        Theme::default_dark(),
        width,
        200,
        2.,
        false,
    )
    .with_padding(Insets::ZERO)
}

fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}

fn pointer(pos: Point, down: bool) -> Event {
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
fn actions_preserve_targets_across_sizes_and_density() {
    for mut theme in [Theme::default_light(), Theme::default_dark()] {
        for density in [Density::Comfortable, Density::Compact] {
            theme.spacing = Spacing::for_density(density);
            for compact in [true, false] {
                let ctx = UiContext {
                    theme: &theme,
                    compact,
                    scale_factor: 2.,
                    focus_visible: true,
                    focused: None,
                };
                for width in [260., 280., 320., 390., 440., 480., 520., 610., 1050.] {
                    let mut bar = ControlBar::new();
                    let mut working = Vec::new();
                    for (state, n) in [
                        (S::Working, 3),
                        (S::Paused, 3),
                        (S::UserControl, 2),
                        (S::Ended, 0),
                    ] {
                        bar.set_state(state);
                        let size =
                            bar.measure(Constraints::loose(Size::new(width, f32::INFINITY)), &ctx);
                        let bounds = Rect::new(0., 0., width, size.height);
                        let node = bar.layout(bounds, &ctx);
                        let findings = audit_tree(&node, bounds, compact);
                        assert!(findings.is_empty(), "{width} {state:?} {findings:#?}");
                        let buttons: Vec<_> = node
                            .children
                            .iter()
                            .filter(|c| c.interactive)
                            .map(|c| c.bounds)
                            .collect();
                        assert_eq!(buttons.len(), n);
                        for r in &buttons {
                            assert!(
                                r.width >= ctx.control_height() && r.height >= ctx.control_height()
                            );
                        }
                        for pair in buttons.windows(2) {
                            assert!(pair[1].x - pair[0].right() >= theme.spacing.touch_gap - 0.01);
                        }
                        if state == S::UserControl {
                            assert_eq!(
                                working.last(),
                                buttons.last(),
                                "Stop moved on takeover at {width}"
                            );
                        }
                        if state == S::Paused {
                            assert_eq!(working, buttons);
                        }
                        if state == S::Working {
                            working = buttons;
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn pointer_cancel_gaps_and_external_state() {
    let mut h = bar(260);
    h.compact = true;
    let controls = h.layout().children;
    let first = controls.iter().find(|n| n.label == "Pause").unwrap().bounds;
    let gap = Point::new(first.right(), first.center().y);
    assert!(!h.dispatch(&pointer(gap, true)).handled);
    assert!(h.dispatch(&pointer(first.center(), true)).needs_repaint);
    assert_eq!(h.widget.state(), S::Working);
    h.dispatch(&pointer(gap, false));
    assert!(h.widget.take_action().is_none());
    h.dispatch(&pointer(first.center(), true));
    h.widget.set_state(S::Paused);
    h.layout();
    h.dispatch(&pointer(first.center(), false));
    assert_eq!(h.widget.state(), S::Paused);
    assert!(h.widget.take_action().is_none());
    for (name, action, state) in [
        ("Resume", A::Resume, S::Working),
        ("Take control", A::TakeControl, S::UserControl),
        ("Hand back", A::HandBack, S::Working),
        ("Stop", A::Stop, S::Ended),
    ] {
        let pt = h
            .layout()
            .children
            .iter()
            .find(|n| n.label == name)
            .unwrap()
            .bounds
            .center();
        h.dispatch(&pointer(pt, true));
        h.dispatch(&pointer(pt, false));
        assert_eq!(h.widget.take_action(), Some(action));
        assert_eq!(h.widget.state(), state);
    }
    h.layout();
    assert!(!h.dispatch(&pointer(first.center(), true)).handled);
    assert!(!h.dispatch(&key(Key::Enter)).handled);
    assert!(h.widget.take_action().is_none());
    assert!(!h.is_tick_armed());
}

#[test]
fn keyboard_and_accessibility_use_the_same_transitions() {
    let mut h = bar(740);
    h.focused = Some(h.widget.id());
    for (keys, action, state) in [
        (vec![Key::Enter], A::Pause, S::Paused),
        (vec![Key::Character(' ')], A::Resume, S::Working),
        (
            vec![Key::ArrowRight, Key::Enter],
            A::TakeControl,
            S::UserControl,
        ),
        (vec![Key::Enter], A::HandBack, S::Working),
        (vec![Key::ArrowLeft, Key::Enter], A::Pause, S::Paused),
    ] {
        h.layout();
        for k in keys {
            assert!(h.dispatch(&key(k)).handled);
        }
        assert_eq!(h.widget.state(), state);
        assert_eq!(h.widget.take_action(), Some(action));
    }
    let id = h
        .layout()
        .children
        .iter()
        .find(|n| n.label == "Stop")
        .unwrap()
        .id;
    assert!(
        h.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert_eq!(h.widget.state(), S::Ended);
    assert_eq!(h.widget.take_action(), Some(A::Stop));
    assert!(
        !h.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
}

#[test]
fn escape_cancels_and_tab_hands_back_focus_at_both_edges() {
    let mut h = bar(320);
    let pt = h
        .layout()
        .children
        .iter()
        .find(|n| n.label == "Take control")
        .unwrap()
        .bounds
        .center();
    h.dispatch(&pointer(pt, true));
    assert!(h.dispatch(&key(Key::Escape)).handled);
    h.dispatch(&pointer(pt, false));
    assert!(h.widget.take_action().is_none());
    assert!(h.dispatch(&key(Key::Tab)).handled);
    assert!(!h.dispatch(&key(Key::Tab)).handled);
    let backwards = Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
    };
    assert!(!h.dispatch(&backwards).handled);
    assert_eq!(h.widget.state(), S::Working);
}
