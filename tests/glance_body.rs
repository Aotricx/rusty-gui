//! Cards about body and health: what a person sees, hears and can reach in each size.
use rusty_gui::{AccessAction, AccessValue, platform::headless::HeadlessHost, prelude::*};

const STATES: [fn() -> GlanceState; 4] = [
    || GlanceState::Live,
    || GlanceState::Stale("4 min ago".into()),
    || GlanceState::Offline("Sensor is off".into()),
    || GlanceState::Missing("Put on the sensor".into()),
];

fn host<W: Widget>(widget: W, size: GlanceSize, theme: Theme, compact: bool) -> HeadlessHost<W> {
    let room = size.ideal_size();
    HeadlessHost::new(
        widget,
        theme,
        room.width as u32,
        room.height as u32,
        2.,
        compact,
    )
    .with_padding(Insets::ZERO)
}

/// Every size and state in both themes, with mouse and touch, paints and has no faults.
fn audit<W: Widget>(make: impl Fn(GlanceSize, GlanceState) -> W) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for size in GlanceSize::ALL {
                for state in STATES {
                    let mut h = host(make(size, state()), size, theme.clone(), compact);
                    let findings = h.audit();
                    assert!(findings.is_empty(), "{size:?} {:?}: {findings:?}", state());
                    h.render();
                }
            }
        }
    }
}

fn said<W: Widget>(h: &mut HeadlessHost<W>) -> String {
    let id = h.widget.id();
    let tree = h.accessibility_tree();
    let node = tree.find(id).expect("the card is in the tree");
    format!(
        "{}: {}",
        node.label,
        node.description.clone().unwrap_or_default()
    )
}

fn heart(size: GlanceSize, state: GlanceState) -> HeartRate {
    let day = (0..24).map(|h| (h != 5).then_some((55 + h, 70 + 3 * h)));
    HeartRate::new(state.has_value().then_some(72))
        .with_size(size)
        .with_zones([
            HeartZone::new("Rest", 0, 725),
            HeartZone::new("Easy", 70, 95),
        ])
        .with_resting(54)
        .with_highest(121, 17 * 60 + 40)
        .with_day(day, 17)
        .with_beats([830., 850., 820.])
        .with_state(state)
}

#[test]
fn heart_rate_has_no_layout_faults_in_any_size_and_state() {
    audit(heart);
}

#[test]
fn heart_rate_says_the_number_its_zone_and_whether_it_is_current() {
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    let theme = Theme::default_light;
    let large = GlanceSize::Large;
    let mut h = host(heart(large, GlanceState::Live), large, theme(), false);
    assert_eq!(
        said(&mut h),
        "Heart rate: 72 beats per minute, Easy, Resting 54, Highest 121, 17:40, Rest 12h 5m, \
         Easy 1h 35m"
    );
    let medium = GlanceSize::Medium;
    let mut h = host(heart(medium, GlanceState::Live), medium, theme(), false);
    assert!(said(&mut h).ends_with("Today 55\u{2013}121"));
    let small = GlanceSize::Small;
    let mut h = host(heart(small, STATES[1]()), small, theme(), false);
    assert_eq!(
        said(&mut h),
        "Heart rate: 72 beats per minute, 4 min ago, Easy"
    );
    let mut h = host(heart(small, STATES[3]()), small, theme(), false);
    assert_eq!(said(&mut h), "Heart rate: No reading, Put on the sensor");
}

#[test]
fn an_hour_of_the_day_can_be_read_with_keys_mouse_and_screen_reader() {
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    let size = GlanceSize::Large;
    let mut h = host(
        heart(size, GlanceState::Live),
        size,
        Theme::default_dark(),
        false,
    );
    let chart = h.layout().children[0].clone();
    let value = |h: &mut HeadlessHost<HeartRate>| {
        let tree = h.accessibility_tree();
        match tree.find(chart.id).and_then(|n| n.value.clone()) {
            Some(AccessValue::Number {
                text: Some(text), ..
            }) => text,
            other => panic!("{other:?}"),
        }
    };
    h.press_key(Key::Tab);
    h.press_key(Key::End);
    assert_eq!(h.widget.selected_hour(), Some(17));
    h.press_key(Key::ArrowRight);
    assert_eq!(
        h.widget.selected_hour(),
        Some(17),
        "no hour that has not come yet"
    );
    h.press_key(Key::ArrowLeft);
    assert_eq!(value(&mut h), "16:00  71\u{2013}118");
    h.press_key(Key::Escape);
    assert_eq!(h.widget.selected_hour(), None);
    assert!(
        h.perform_accessibility_action(chart.id, &AccessAction::SetValueNumber(5.))
            .handled
    );
    assert_eq!(value(&mut h), "05:00  No reading");
    let r = chart.bounds;
    h.dispatch(&Event::PointerMove(Point::new(r.x + 2., r.center().y)));
    assert_eq!(h.widget.selected_hour(), Some(0));
}

#[test]
fn nothing_beats_while_the_reading_is_old_or_motion_is_reduced() {
    let size = GlanceSize::Medium;
    for (state, reduced, moves) in [(0, false, true), (0, true, false), (1, false, false)] {
        let mut theme = Theme::default_dark();
        theme.motion.reduced = reduced;
        let mut h = host(heart(size, STATES[state]()), size, theme, false);
        h.render();
        h.dispatch(&Event::Tick { dt_ms: 16. });
        assert_eq!(
            h.widget.wants_tick(),
            moves,
            "state {state}, reduced {reduced}"
        );
        assert_eq!(h.is_tick_armed(), moves);
    }
}

#[test]
fn a_change_of_size_ends_in_the_new_layout() {
    let old = GlanceState::Stale("4 min ago".into());
    let mut h = host(
        heart(GlanceSize::Small, old),
        GlanceSize::Large,
        Theme::default_dark(),
        false,
    );
    assert!(h.layout().children.is_empty());
    h.widget.set_size(Some(GlanceSize::Large));
    assert_eq!(h.layout().children.len(), 1);
    assert!(h.widget.wants_tick());
    for _ in 0..30 {
        h.dispatch(&Event::Tick { dt_ms: 16. });
        h.render();
    }
    assert!(!h.widget.wants_tick());
}
