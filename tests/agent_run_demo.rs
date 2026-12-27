//! Exercise the live run as embedded by the public guide.
#[allow(dead_code)]
#[path = "../examples/ai_workbench.rs"]
mod example;
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::{
    input::{PointerInfo, PointerKind},
    prelude::*,
};
use support::*;

#[test]
fn the_clock_stops_for_a_person_and_the_route_follows_their_choice() {
    for compact in [false, true] {
        for mut theme in [Theme::default_dark(), Theme::default_light()] {
            theme.motion.reduced = compact;
            let demo = example::build(Some("agent-run"), &theme).expect("agent run");
            let mut h = host_at(demo, theme, if compact { 320 } else { 720 }, compact);
            assert_still(&mut h);
            assert!(h.audit().is_empty());
            if compact {
                let pos = node(&mut h, "Play").bounds.center();
                let button = MouseButton::Left;
                let modifiers = Modifiers::default();
                for e in [
                    Event::PointerDown {
                        pos,
                        button,
                        modifiers,
                    },
                    Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    },
                ] {
                    h.dispatch_pointer(&e, PointerInfo::new(1, PointerKind::Touch));
                }
            } else {
                assistive_press(&mut h, "Play");
            }
            h.step_tick(3000.);
            fit(&mut h);
            node(&mut h, "Tool calls");
            assert!(h.audit().is_empty());
            keys(&mut h, &[Key::Enter]);
            fit(&mut h);
            node(&mut h, "Play");
            run(&mut h, 12000.);
            assert_still(&mut h);
            assert!(find(&mut h, "Take over").is_none());
            click_on(&mut h, "Play");
            h.step_tick(18000.);
            fit(&mut h);
            node(&mut h, "Waiting for you");
            assert!(h.audit().is_empty());
            assert_still(&mut h);
            click_on(&mut h, "Take over");
            if compact {
                click_on(&mut h, "Footbridge");
            }
            assert!(h.audit().is_empty());
            click_on(&mut h, "Hand back");
            h.step_tick(1200.);
            fit(&mut h);
            node(
                &mut h,
                if compact {
                    "Check walking time"
                } else {
                    "Check ferry arrival"
                },
            );
            h.step_tick(18000.);
            fit(&mut h);
            node(
                &mut h,
                if compact {
                    "Walk over"
                } else {
                    "Take the west ferry"
                },
            );
            node(&mut h, "Evidence");
            node(&mut h, "Replay");
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            run(&mut h, 500.);
            assert_still(&mut h);
            click_on(
                &mut h,
                if compact {
                    "Trail notes"
                } else {
                    "Ferry board"
                },
            );
            click_on(&mut h, "Open source");
            click_on(&mut h, "Back to answer");
            click_on(&mut h, "Replay");
            node(&mut h, "Pause");
            assert!(find(&mut h, "Evidence").is_none());
        }
    }
}

#[test]
fn restart_during_a_handoff_asks_again() {
    let demo = example::build(Some("agent-run"), &Theme::default_dark()).expect("agent run");
    let mut h = host(demo);
    click_on(&mut h, "Play");
    h.step_tick(7000.);
    click_on(&mut h, "Take over");
    click_on(&mut h, "Restart");
    h.step_tick(7000.);
    fit(&mut h);
    node(&mut h, "Take over");
    assert!(find(&mut h, "Hand back").is_none());
}
