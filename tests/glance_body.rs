//! Cards about body and health: what a person sees, hears and can reach in each size.
use rusty_gui::{AccessAction, AccessValue, platform::headless::HeadlessHost, prelude::*};

const STATES: [fn() -> GlanceState; 4] = [
    || GlanceState::Live,
    || GlanceState::Stale("4 min ago".into()),
    || GlanceState::Offline("Sensor is off".into()),
    || GlanceState::Missing("Put on the sensor".into()),
];

fn host<W: Widget>(widget: W, size: GlanceSize, theme: Theme, compact: bool) -> HeadlessHost<W> {
    let mut room = size.ideal_size();
    // A phone of 320, less its margins.
    if compact && size != GlanceSize::Small {
        room.width = 296.;
    }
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

fn rings(size: GlanceSize, state: GlanceState) -> ActivityRings {
    let day = |short: &str, name: &str, move_: Option<f64>, exercise: Option<f64>| {
        ActivityDay::new(short, name, [move_, exercise])
    };
    let has = state.has_value();
    ActivityRings::new([
        ActivityGoal::new("Move", has.then_some(412.), 520.).with_unit("kcal"),
        ActivityGoal::new("Exercise", has.then_some(31.), 30.).with_unit("min"),
    ])
    .with_days(
        [
            day("Mon", "Monday", Some(540.), Some(34.)),
            day("Tue", "Tuesday", None, None),
            day("Wed", "Wednesday", None, None),
            day("Thu", "Thursday", None, None),
        ],
        2,
    )
    .with_size(size)
    .with_state(state)
}

#[test]
fn activity_rings_have_no_layout_faults_in_any_size_and_state() {
    audit(rings);
}

#[test]
fn another_day_of_activity_is_chosen_by_key_touch_and_screen_reader() {
    let size = GlanceSize::Large;
    let mut h = host(
        rings(size, GlanceState::Live),
        size,
        Theme::default_dark(),
        true,
    );
    let today = "Activity: Today, Move 412 of 520 kcal, Exercise 31 of 30 min";
    assert_eq!(said(&mut h), today);
    let days = h.layout().children[0].children.clone();
    assert!(
        days.iter()
            .all(|d| d.bounds.width >= 44. && d.bounds.height >= 44.)
    );
    h.press_key(Key::Tab);
    h.press_key(Key::Home);
    assert_eq!(h.widget.take_changed(), Some(0));
    assert_eq!(h.widget.reached(), 2);
    assert!(said(&mut h).starts_with("Activity: Monday, Move 540 of 520 kcal"));
    h.click_on(&days[1].label).expect("Tuesday is there");
    assert_eq!(h.widget.selected_day(), Some(1));
    assert!(said(&mut h).contains("Move No reading"));
    h.perform_accessibility_action(days[2].id, &AccessAction::Press);
    assert_eq!(h.widget.take_changed(), Some(2));
    assert_eq!(said(&mut h), today);
    for _ in 0..40 {
        h.step_tick(16.);
    }
    assert!(!h.is_tick_armed(), "nothing moves once the rings are there");
}

#[test]
fn a_week_on_a_narrow_phone_keeps_days_wide_enough_to_press() {
    let size = GlanceSize::Large;
    for (today, first, last) in [(3, "Day 0", "Day 5"), (6, "Day 1", "Day 6")] {
        let days = (0..7).map(|i| ActivityDay::new("D", format!("Day {i}"), [Some(1.)]));
        let goal = ActivityGoal::new("Move", 1., 2.);
        let card = ActivityRings::new([goal]).with_days(days, today);
        let card = card.with_size(size);
        let mut h = HeadlessHost::new(card, Theme::default_light(), 296, 360, 1., true)
            .with_padding(Insets::ZERO);
        let days = h.layout().children[0].children.clone();
        assert!(days.iter().all(|d| d.bounds.width >= 44.));
        assert!(days[0].label.starts_with(first), "{}", days[0].label);
        assert!(days[5].label.starts_with(last), "{}", days[5].label);
        h.press_key(Key::Tab);
        h.press_key(Key::Home);
        assert_eq!(h.widget.selected_day(), Some(usize::from(today == 6)));
    }
}

fn night(size: GlanceSize, state: GlanceState) -> SleepNight {
    use SleepStage::{Awake, Deep, Dream, Light};
    let phases = [
        (Light, 30),
        (Deep, 60),
        (Awake, 1),
        (Light, 100),
        (Light, 20),
        (Dream, 90),
    ];
    let known = if state.has_value() { &phases[..] } else { &[] };
    SleepNight::new(23 * 60 + 10, known.iter().copied())
        .with_size(size)
        .with_state(state)
}

#[test]
fn a_night_has_no_layout_faults_in_any_size_and_state() {
    audit(night);
}

#[test]
fn a_night_past_midnight_tells_when_each_phase_began_and_ended() {
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    let size = GlanceSize::Large;
    let make = || night(size, GlanceState::Live);
    let mut h = host(make(), size, Theme::default_dark(), false);
    assert_eq!(
        said(&mut h),
        "Sleep: Asleep 5h, 23:10\u{2013}04:11, Awake 1m, Dream 1h 30m, Light 2h 30m, Deep 1h"
    );
    let picture = h.layout().children[0].clone();
    h.press_key(Key::Tab);
    h.press_key(Key::Home);
    h.press_key(Key::ArrowRight);
    let deep = Some((SleepStage::Deep, 23 * 60 + 40, 40));
    assert_eq!(h.widget.selected(), deep);
    h.press_key(Key::Escape);
    assert_eq!(h.widget.selected(), None);
    // The single minute awake can still be found with the mouse.
    let r = picture.bounds;
    let found = (0..r.width as usize).any(|x| {
        let at = Point::new(r.x + x as f32, r.center().y);
        h.dispatch(&Event::PointerMove(at));
        h.widget.selected().map(|s| s.0) == Some(SleepStage::Awake)
    });
    assert!(found);
    h.perform_accessibility_action(picture.id, &AccessAction::SetValueNumber(4.));
    let dream = Some((SleepStage::Dream, 161, 251));
    assert_eq!(h.widget.selected(), dream);
    for _ in 0..40 {
        h.step_tick(16.);
    }
    assert!(!h.is_tick_armed(), "a night rests once it is there");
}

fn workout(size: GlanceSize, state: GlanceState) -> WorkoutCard {
    WorkoutCard::new("Evening run", 3600 + 24 * 60 + 6)
        .with_measures([
            WorkoutMeasure::new("Distance", "5.24", "km"),
            WorkoutMeasure::new("Heart rate", "148", "bpm"),
        ])
        .with_goal("of 8 km", 0.6)
        .with_splits([
            WorkoutSplit::new("1", 12.2, "4:56"),
            WorkoutSplit::new("2", 12.9, "4:39"),
            WorkoutSplit::new("3", 12.5, "4:48"),
        ])
        .with_size(size)
        .with_state(state)
}

#[test]
fn a_workout_has_no_layout_faults_while_it_runs_and_during_a_break() {
    audit(workout);
    audit(|size, state| workout(size, state).with_paused(true));
}

#[test]
fn a_workout_is_ended_only_during_a_break() {
    let size = GlanceSize::Medium;
    let make = || workout(size, GlanceState::Live);
    let mut h = host(make(), size, Theme::default_dark(), true);
    assert_eq!(
        said(&mut h),
        "Evening run: 1:24:06, Distance 5.24 km of 8 km, Heart rate 148 bpm"
    );
    assert!(h.click_on("End").is_err());
    h.click_on("Pause").expect("a break is one press away");
    assert_eq!(h.widget.take_action(), Some(WorkoutAction::Pause));
    assert!(said(&mut h).starts_with("Evening run: Paused, 1:24:06"));
    h.click_on("End").expect("the end is there during a break");
    assert_eq!(h.widget.take_action(), Some(WorkoutAction::End));
    h.click_on("Resume").expect("and so is the way back");
    assert_eq!(h.widget.take_action(), Some(WorkoutAction::Resume));
    assert!(!h.widget.is_paused());
    // Nobody can stop a watch that is not connected.
    h.widget
        .set_state(GlanceState::Offline("Watch is off".into()));
    h.layout();
    let _ = h.click_on("Pause");
    assert_eq!(h.widget.take_action(), None);
}

#[test]
fn the_parts_of_a_workout_are_read_with_the_keyboard() {
    let size = GlanceSize::Large;
    let make = || workout(size, GlanceState::Live);
    let mut h = host(make(), size, Theme::default_light(), false);
    let splits = h.layout().children[1].id;
    let value = |h: &mut HeadlessHost<WorkoutCard>| {
        let tree = h.accessibility_tree();
        format!("{:?}", tree.find(splits).and_then(|n| n.value.clone()))
    };
    h.press_key(Key::Tab);
    h.press_key(Key::Tab);
    h.press_key(Key::Home);
    assert!(value(&mut h).contains("1  4:56"), "{}", value(&mut h));
    h.press_key(Key::ArrowRight);
    assert!(
        value(&mut h).contains("2  4:39, Fastest"),
        "{}",
        value(&mut h)
    );
    h.widget.set_done(0.7);
    assert!(h.widget.wants_tick());
    for _ in 0..40 {
        h.step_tick(16.);
    }
    assert!(!h.is_tick_armed(), "the runner stands until the next news");
}

fn breathing(size: GlanceSize, state: GlanceState) -> BreathingGuide {
    let patterns = [
        BreathPattern::new("Short", [2., 1., 2., 0.]),
        BreathPattern::new("Even", [5., 0., 5., 0.]),
    ];
    BreathingGuide::new(patterns, 2)
        .with_size(size)
        .with_state(state)
}

#[test]
fn a_breathing_guide_has_no_layout_faults_at_rest_and_while_it_runs() {
    audit(breathing);
    audit(|size, state| {
        let mut guide = breathing(size, state);
        guide.seek(1.4);
        guide
    });
}

#[test]
fn a_breathing_guide_leads_through_every_breath_and_comes_to_rest() {
    let size = GlanceSize::Small;
    let make = || breathing(size, GlanceState::Live);
    let mut h = host(make(), size, Theme::default_light(), false);
    assert!(!h.is_tick_armed());
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_event(), Some(BreathEvent::Started));
    let mut heard = Vec::new();
    for _ in 0..104 {
        if let Some(phase) = h.widget.phase() {
            if heard.last() != Some(&phase) {
                heard.push(phase);
            }
        }
        h.dispatch(&Event::Tick { dt_ms: 100. });
    }
    use BreathPhase::{Hold, In, Out};
    assert_eq!(heard, [In, Hold, Out, In, Hold, Out]);
    assert_eq!(h.widget.take_event(), Some(BreathEvent::Finished));
    assert_eq!(said(&mut h), "Breathe: Finished, 2 breaths");
    assert!(!h.widget.wants_tick());
}

#[test]
fn another_breathing_pattern_begins_with_its_first_breath() {
    let size = GlanceSize::Large;
    let make = || breathing(size, GlanceState::Live);
    let mut h = host(make(), size, Theme::default_dark(), true);
    h.widget.seek(6.);
    assert_eq!(said(&mut h), "Breathe: Breathe in, Breath 2 of 2");
    h.click_on("Even 5 \u{b7} 5").expect("a pattern to choose");
    assert_eq!(h.widget.chosen(), 1);
    assert_eq!(said(&mut h), "Breathe: Breathe in, Breath 1 of 2");
    h.click_on("Stop").expect("the water stops it");
    assert_eq!(h.widget.take_event(), Some(BreathEvent::Stopped));
    assert!(!h.widget.is_running());
}

#[test]
fn with_reduced_motion_the_breath_is_told_in_whole_seconds() {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    let size = GlanceSize::Medium;
    let mut h = host(breathing(size, GlanceState::Live), size, theme, false);
    h.layout();
    h.widget.start();
    let painted = (0..20)
        .filter(|_| h.dispatch(&Event::Tick { dt_ms: 100. }).needs_repaint)
        .count();
    assert_eq!(painted, 2, "two seconds, two pictures");
}

fn water(size: GlanceSize, state: GlanceState) -> WaterDay {
    let known = state.has_value();
    let drinks = [(630, 400.), (490, 250.)].into_iter().filter(|_| known);
    WaterDay::new(1000.)
        .with_drinks(drinks)
        .with_amounts([200., 300.])
        .with_size(size)
        .with_state(state)
}

#[test]
fn a_day_of_water_has_no_layout_faults_in_any_size_and_state() {
    audit(water);
}

#[test]
fn a_drink_is_added_at_once_and_can_be_taken_back() {
    let size = GlanceSize::Large;
    let make = || water(size, GlanceState::Live);
    let mut h = host(make(), size, Theme::default_light(), true);
    assert_eq!(said(&mut h), "Water: 650 ml of 1000 ml");
    h.click_on("Add 300 ml").expect("an amount to add");
    assert_eq!(h.widget.take_action(), Some(WaterAction::Add(300.)));
    h.click_on("Add 200 ml").expect("another one");
    assert_eq!(said(&mut h), "Water: 1150 ml of 1000 ml, Goal reached");
    h.click_on("Take back").expect("the way back");
    assert_eq!(h.widget.take_action(), Some(WaterAction::Undo(200.)));
    assert_eq!(h.widget.total(), 950.);
    // The app writes the drink down with its time. It does not count twice.
    let list = [(490, 250.), (630, 400.), (720, 300.)];
    h.widget.set_drinks(list);
    assert_eq!(h.widget.total(), 950.);
    h.click_on("Take back").expect("the way back");
    assert_eq!(h.widget.take_action(), Some(WaterAction::Undo(300.)));
}

#[test]
fn the_water_comes_to_rest_and_stands_still_with_reduced_motion() {
    for (reduced, most) in [(false, 130), (true, 1)] {
        let mut theme = Theme::default_dark();
        theme.motion.reduced = reduced;
        let size = GlanceSize::Medium;
        let mut h = host(water(size, GlanceState::Live), size, theme, false);
        h.layout();
        assert!(!h.widget.wants_tick());
        h.press_key(Key::Tab);
        h.press_key(Key::Enter);
        assert_eq!(h.widget.total(), 850.);
        let frames = (0..400).take_while(|_| h.step_tick(16.).is_some()).count();
        assert!(frames <= most, "reduced {reduced}: {frames} frames");
        assert!(!h.widget.wants_tick());
    }
}

fn doses(size: GlanceSize, state: GlanceState) -> DosesToday {
    let known = state.has_value();
    let list = [
        MedicineDose::new(21 * 60, "Magnesium", "2 tablets"),
        MedicineDose::new(8 * 60, "Vitamin D", "1 tablet").with_taken(true),
        MedicineDose::new(13 * 60, "Vitamin C", ""),
    ];
    DosesToday::new(list.into_iter().filter(|_| known))
        .with_now(13 * 60 + 5)
        .with_size(size)
        .with_state(state)
}

#[test]
fn the_doses_of_a_day_have_no_layout_faults_in_any_size_and_state() {
    audit(doses);
    audit(|size, state| {
        let many =
            (0..9).map(|i| MedicineDose::new(420 + i * 90, format!("Medicine {i}"), "1 tablet"));
        DosesToday::new(many).with_size(size).with_state(state)
    });
}

/// Lets time pass until it is `ms` later or nothing asks for it any more.
fn wait<W: Widget>(h: &mut HeadlessHost<W>, ms: u32) -> u32 {
    (0..ms / 10)
        .take_while(|_| h.step_tick(10.).is_some())
        .count() as u32
        * 10
}

#[test]
fn a_double_press_marks_a_dose_once_and_undo_is_always_meant() {
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    let size = GlanceSize::Medium;
    let make = || doses(size, GlanceState::Live);
    let mut h = host(make(), size, Theme::default_light(), true);
    let due = "Medicines: 13:00 Vitamin C, Due, 1 of 3 taken";
    let taken = "Medicines: 13:00 Vitamin C, Taken, 2 of 3 taken";
    let next = "Medicines: 21:00 Magnesium \u{b7} 2 tablets, 2 of 3 taken";
    assert_eq!(said(&mut h), due);
    // Twice in a row, by finger and by key.
    h.click_on("Mark taken: Vitamin C").expect("the button");
    wait(&mut h, 200);
    h.click_on("Undo: Vitamin C").expect("the same button");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_changed(), Some((1, true)));
    assert_eq!(said(&mut h), taken);
    wait(&mut h, 400);
    h.click_on("Undo: Vitamin C").expect("the way back");
    assert_eq!(h.widget.take_changed(), Some((1, false)));
    assert_eq!(said(&mut h), due);
    // Left alone, the card goes on to the next dose. Who wanted to undo just then marks nothing.
    wait(&mut h, 600);
    h.click_on("Mark taken: Vitamin C").expect("the button");
    while said(&mut h) == taken {
        assert!(h.step_tick(10.).is_some(), "the card stays on the old dose");
    }
    assert_eq!(said(&mut h), next);
    h.click_on("Mark taken: Magnesium").expect("the button");
    assert_eq!(said(&mut h), next);
    // Then nothing asks for frames any more.
    assert!(wait(&mut h, 5000) < 1000);
    assert!(!h.widget.wants_tick());
}

#[test]
fn every_dose_of_the_list_can_be_marked_and_taken_back() {
    let size = GlanceSize::Large;
    let mut h = host(
        doses(size, GlanceState::Live),
        size,
        Theme::default_dark(),
        false,
    );
    h.layout();
    let taken = |h: &HeadlessHost<DosesToday>| -> Vec<bool> {
        h.widget.doses().iter().map(|d| d.taken).collect()
    };
    // The button, then the list in the order of the times.
    h.press_key(Key::Tab);
    h.press_key(Key::Tab);
    h.press_key(Key::Character(' '));
    assert_eq!(h.widget.take_changed(), Some((0, false)));
    assert_eq!(taken(&h), [false, false, false]);
    h.press_key(Key::Character(' '));
    assert_eq!(taken(&h), [false, false, false], "a double press");
    wait(&mut h, 600);
    h.press_key(Key::Character(' '));
    assert_eq!(taken(&h), [true, false, false]);
    // Without a connection the card tells what was known, and nothing can be marked.
    h.widget.set_state(STATES[2]());
    h.layout();
    wait(&mut h, 600);
    h.press_key(Key::Character(' '));
    assert_eq!(taken(&h), [true, false, false]);
}

fn temperature(size: GlanceSize, state: GlanceState) -> VitalReading {
    let days = [Some(36.5), None, Some(37.9), Some(37.2), Some(36.8)];
    let days = days.into_iter().enumerate();
    let points =
        days.map(|(i, v)| VitalPoint::new(format!("{}", i + 1), format!("{} May", i + 1), v));
    VitalReading::new("Temperature", state.has_value().then_some(36.8), "°C")
        .with_usual(36.2, 37.1)
        .with_points(points)
        .with_size(size)
        .with_state(state)
}

#[test]
fn a_reading_has_no_layout_faults_in_any_size_and_state() {
    audit(temperature);
    audit(|size, state| {
        VitalReading::new("Blood oxygen", 97., "%")
            .with_size(size)
            .with_state(state)
    });
}

#[test]
fn a_reading_says_where_it_lies_and_an_old_one_says_its_age() {
    let size = GlanceSize::Small;
    let theme = Theme::default_light;
    let mut h = host(temperature(size, GlanceState::Live), size, theme(), false);
    let usual = "Usual range 36.2\u{2013}37.1 °C";
    assert_eq!(
        said(&mut h),
        format!("Temperature: 36.8 °C, Usual, {usual}")
    );
    for (value, place) in [
        (36.1, "Below usual"),
        (37.1, "Usual"),
        (38.4, "Above usual"),
    ] {
        h.widget.set_value(value);
        assert_eq!(
            said(&mut h),
            format!("Temperature: {value:.1} °C, {place}, {usual}")
        );
    }
    let mut h = host(temperature(size, STATES[1]()), size, theme(), false);
    assert!(said(&mut h).starts_with("Temperature: 4 min ago, 36.8 °C"));
    let mut h = host(temperature(size, STATES[3]()), size, theme(), false);
    assert_eq!(
        said(&mut h),
        format!("Temperature: Put on the sensor, No reading, {usual}")
    );
    assert_eq!(h.widget.place(), None);
}

#[test]
fn earlier_readings_are_read_one_by_one_and_a_missing_one_says_so() {
    let size = GlanceSize::Large;
    let make = temperature(size, GlanceState::Live);
    let mut h = host(make, size, Theme::default_dark(), true);
    let id = h.widget.id().derived(0);
    let value = |h: &mut HeadlessHost<VitalReading>| {
        let tree = h.accessibility_tree();
        match tree.find(id).and_then(|n| n.value.clone()) {
            Some(AccessValue::Number { text, .. }) => text.unwrap_or_default(),
            other => format!("{other:?}"),
        }
    };
    assert_eq!(value(&mut h), "5 May  36.8 °C");
    h.press_key(Key::Tab);
    for (key, at, text) in [
        (Key::Home, 0, "1 May  36.5 °C"),
        (Key::ArrowRight, 1, "2 May  No reading"),
        (Key::ArrowRight, 2, "3 May  37.9 °C"),
        (Key::End, 4, "5 May  36.8 °C"),
    ] {
        h.press_key(key);
        assert_eq!(h.widget.selected(), Some(at));
        assert_eq!(value(&mut h), text);
    }
    h.press_key(Key::Escape);
    assert_eq!(h.widget.selected(), None);
}

fn steps(size: GlanceSize, state: GlanceState) -> StepsToday {
    StepsToday::new(4000)
        .with_hours(8, [600, 0, 1900])
        .with_facts([("Distance", "1.8", "km")])
        .with_size(size)
        .with_state(state)
}

#[test]
fn a_day_of_steps_has_no_layout_faults_in_any_size_and_state() {
    audit(steps);
    // Before the first step, without a goal, and awake all day and night.
    audit(|size, state| StepsToday::new(0).with_size(size).with_state(state));
    audit(|size, state| {
        let day = StepsToday::new(8000).with_hours(0, [900; 30]);
        day.with_size(size).with_state(state)
    });
}

#[test]
fn steps_are_counted_and_said_in_the_way_of_the_language() {
    let size = GlanceSize::Large;
    for (tag, count) in [
        ("en-US", "2,500 of 4,000 steps"),
        ("de-DE", "2.500 of 4.000 steps"),
    ] {
        let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag(tag));
        let make = steps(size, GlanceState::Live);
        let mut h = host(make, size, Theme::default_light(), false);
        assert_eq!(said(&mut h), format!("Steps: {count}, Distance 1.8 km"));
    }
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    let make = steps(size, GlanceState::Live);
    let mut h = host(make, size, Theme::default_light(), false);
    h.layout();
    // More steps come in: the stairs grow to the goal and rest.
    h.widget.set_hours(8, [600, 0, 1900, 1500]);
    let text = said(&mut h);
    assert!(text.starts_with("Steps: 4,000 of 4,000 steps, Goal reached"));
    assert!(h.widget.wants_tick());
    assert!((10..=600).contains(&wait(&mut h, 3000)));
    assert!(!h.widget.wants_tick());
}

#[test]
fn the_steps_of_an_hour_are_read_with_the_keyboard() {
    let _locale = rusty_gui::locale::scoped(rusty_gui::locale::Formats::for_tag("en-GB"));
    let size = GlanceSize::Large;
    let make = steps(size, GlanceState::Live);
    let mut h = host(make, size, Theme::default_dark(), true);
    let id = h.widget.id().derived(0);
    let value = |h: &mut HeadlessHost<StepsToday>| {
        let tree = h.accessibility_tree();
        match tree.find(id).and_then(|n| n.value.clone()) {
            Some(AccessValue::Number { text, .. }) => text.unwrap_or_default(),
            other => format!("{other:?}"),
        }
    };
    h.press_key(Key::Tab);
    for (key, at, steps) in [
        (Key::Home, 0, "600 steps"),
        (Key::ArrowRight, 1, "0 steps"),
        (Key::End, 2, "1,900 steps"),
    ] {
        h.press_key(key);
        assert_eq!(h.widget.selected(), Some(at));
        assert!(value(&mut h).ends_with(steps), "{}", value(&mut h));
    }
}

#[test]
fn a_day_without_water_begins_at_a_plain_zero() {
    let card = WaterDay::new(2000.);
    assert!(card.total().is_sign_positive());
    let mut host = HeadlessHost::new(card, Theme::default_dark(), 220, 220, 1., false);
    let tree = host.accessibility_tree();
    assert!(
        tree.iter().all(|n| !n.label.contains('-')),
        "{:?}",
        tree.iter().next()
    );
}
