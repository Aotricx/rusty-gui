//! Row commands keep their own space and remain reachable from the body.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn press(pos: Point, down: bool) -> Event {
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
fn leaving_for_a_confirmation_keeps_the_buttons_in_place_until_unpinned() {
    let copy = shared(Button::new("Copy"));
    let mut h = HeadlessHost::new(
        RevealActions::new(Button::new("Open"), copy.clone()),
        Theme::default_dark(),
        480,
        110,
        2.,
        false,
    );
    let before = h.layout();
    let body = before.children[0].bounds;
    assert!(!h.widget.is_revealed());
    h.dispatch(&Event::PointerMove(body.center()));
    let shown = h.layout();
    assert_eq!(body, shown.children[0].bounds);
    let action = shown.children[1].bounds;
    assert!(body.right() < action.x);
    h.dispatch(&Event::PointerMove(Point::new(
        body.right() + 1.,
        body.center().y,
    )));
    assert!(h.widget.is_revealed());
    h.dispatch(&Event::PointerMove(action.center()));
    h.dispatch(&press(action.center(), true));
    h.dispatch(&press(action.center(), false));
    assert!(copy.borrow_mut().was_clicked());
    h.widget.set_pinned(true);
    h.dispatch(&Event::PointerMove(Point::new(0., 0.)));
    assert!(h.widget.is_revealed());
    h.widget.set_pinned(false);
    h.layout();
    assert!(!h.widget.is_revealed());
    assert_eq!(h.layout().children[0].bounds, body);
}

#[test]
fn tab_enters_the_body_visits_each_command_then_leaves() {
    let yes = shared(Button::new("Confirm"));
    let row = RevealActions::new(
        Button::new("Open"),
        Row::new().push(Button::new("Edit")).push(yes.clone()),
    );
    let mut h = HeadlessHost::new(row, Theme::default_light(), 500, 128, 2., false);
    h.layout();
    h.press_key(Key::Tab);
    h.layout();
    assert!(h.widget.is_revealed());
    h.press_key(Key::Tab);
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert!(yes.borrow_mut().was_clicked());
    assert!(!h.press_key(Key::Tab).handled);
}

#[test]
fn phone_and_assistive_users_can_act_without_hover() {
    for mut theme in [Theme::default_dark(), Theme::default_light()] {
        theme.motion.reduced = true;
        for compact in [false, true] {
            for width in [320, 390] {
                let save = shared(IconButton::new(IconName::Star, "Favorite"));
                let row = RevealActions::new(Text::new("Ada Lovelace • ".repeat(12)), save.clone())
                    .with_placement(ActionPlacement::Below);
                let mut h = HeadlessHost::new(row, theme.clone(), width, 640, 2., compact);
                let root = h.layout();
                let r = root.children[1].bounds;
                assert!(r.y - root.children[0].bounds.bottom() >= 8.);
                assert!(h.audit().is_empty());
                assert!(h.accessibility_tree().find_by_name("Favorite").is_some());
                let id = save.borrow().id();
                assert!(
                    h.perform_accessibility_action(id, &AccessAction::Press)
                        .handled
                );
                assert!(save.borrow_mut().was_clicked());
                if compact {
                    assert!(h.widget.is_revealed());
                    for phase in [TouchPhase::Started, TouchPhase::Ended] {
                        h.dispatch(&Event::Touch {
                            id: 8,
                            phase,
                            pos: r.center(),
                        });
                    }
                    assert!(save.borrow_mut().was_clicked());
                }
                h.dispatch(&Event::PointerMove(r.center()));
                assert!(!h.is_tick_armed());
                assert!(h.audit().is_empty());
            }
        }
    }
}
#[test]
fn no_commands_take_no_space() {
    let mut h = HeadlessHost::new(
        RevealActions::new(Text::new(""), Row::new()),
        Theme::default_dark(),
        320,
        120,
        2.,
        true,
    );
    assert!(h.audit().is_empty());
    assert_eq!(h.layout().children[0].bounds.width, 272.);
}

#[test]
fn a_pointer_can_cross_to_the_confirmation_after_the_primary_action() {
    let ask = shared(IconButton::new(IconName::Archive, "Archive"));
    let confirm = shared(IconButton::new(IconName::Check, "Confirm archive"));
    let row = RevealActions::new(
        Text::new("Field notes"),
        Row::new().push(ask.clone()).push(confirm.clone()),
    );
    let mut h = HeadlessHost::new(row, Theme::default_light(), 420, 120, 2., false);
    let actions = h.layout().children[1].children.clone();
    let a = actions[0].bounds.center();
    let b = actions[1].bounds.center();
    h.dispatch(&Event::PointerMove(a));
    h.dispatch(&Event::Tick { dt_ms: 120. });
    h.dispatch(&press(a, true));
    h.dispatch(&press(a, false));
    assert!(ask.borrow_mut().was_clicked());
    h.widget.set_pinned(true);
    h.dispatch(&Event::PointerMove(Point::new(0., 0.)));
    h.dispatch(&Event::PointerMove(b));
    h.dispatch(&press(b, true));
    h.dispatch(&press(b, false));
    assert!(confirm.borrow_mut().was_clicked());
    h.widget.set_pinned(false);
    h.dispatch(&Event::PointerMove(Point::new(0., 0.)));
    h.dispatch(&Event::Tick { dt_ms: 240. });
    assert!(!h.widget.is_revealed());
    assert!(!h.widget.wants_tick());
}
