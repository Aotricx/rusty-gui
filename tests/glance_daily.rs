//! The glance cards for daily life and health: what a person does with them, what they say to
//! the app, and that every state stands right in every size.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

type Host<W> = HeadlessHost<W>;

/// A card alone in a window of its size.
fn host<W: Widget>(card: W, size: GlanceSize, theme: Theme, compact: bool) -> Host<W> {
    let ideal = size.ideal_size();
    let (w, h) = (ideal.width as u32, ideal.height as u32);
    let mut host = HeadlessHost::new(card, theme, w, h, 1., compact).with_padding(Insets::all(0.));
    host.layout();
    host
}
fn large<W: Widget>(card: W) -> Host<W> {
    host(card, GlanceSize::Large, Theme::default_dark(), false)
}
fn still<W: Widget>(card: W) -> Host<W> {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    host(card, GlanceSize::Large, theme, false)
}
fn pass<W: Widget>(h: &mut Host<W>, seconds: f32) {
    for _ in 0..(seconds * 50.).round() as u32 {
        h.dispatch(&Event::Tick { dt_ms: 20. });
    }
    h.layout();
}
fn hears<W: Widget>(h: &mut Host<W>, words: &str) -> bool {
    let tree = h.accessibility_tree();
    tree.iter().any(|n| n.label.contains(words))
}
fn click<W: Widget>(h: &mut Host<W>, name: &str) {
    h.click_on(name).unwrap();
    h.layout();
}
/// The place of a control.
fn place<W: Widget>(h: &mut Host<W>, name: &str) -> Rect {
    let tree = h.accessibility_tree();
    let node = tree.iter().find(|n| n.label == name);
    node.unwrap_or_else(|| panic!("no {name}")).bounds
}
fn act<W: Widget>(h: &mut Host<W>, name: &str, action: AccessAction) {
    let tree = h.accessibility_tree();
    let id = tree.iter().find(|n| n.label == name).map(|n| n.id);
    h.perform_accessibility_action(id.unwrap_or_else(|| panic!("no {name}")), &action);
    h.layout();
}
/// Takes hold at one point and lets go at another.
fn pull<W: Widget>(h: &mut Host<W>, from: Point, to: Point) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&Event::PointerDown {
        pos: from,
        button,
        modifiers,
    });
    for i in 1..=8 {
        let k = i as f32 / 8.;
        h.dispatch(&Event::PointerMove(Point::new(
            from.x + (to.x - from.x) * k,
            from.y + (to.y - from.y) * k,
        )));
    }
    h.dispatch(&Event::PointerUp {
        pos: to,
        button,
        modifiers,
    });
    h.layout();
}

fn night() -> BedtimeDial {
    BedtimeDial::new("Weekdays", 22 * 60 + 45, 7 * 60).with_goal(8 * 60)
}
fn pressure() -> PressureLog {
    let readings = [
        PressureReading::new(131., 86., "Monday").with_pulse(70.),
        PressureReading::new(118., 76., "Today").with_pulse(62.),
    ];
    PressureLog::new("Pressure", readings).with_ranges(60.0..=80., 90.0..=120.)
}
fn cycle() -> CycleRing {
    CycleRing::new("Cycle", 28, 12)
        .with_phases([
            CyclePhase::new("Period", 1..=5, 7),
            CyclePhase::new("Fertile", 11..=16, 2).expected(),
        ])
        .with_notes(["Cramps", "Tired"])
}
fn mood() -> MoodDay {
    MoodDay::new("Sunday")
        .with_days([("Fri", Some(0.2)), ("Sat", None)])
        .with_reasons(["Sleep", "Friends"])
}
fn care() -> CareDay {
    let kinds = [
        CareKind::new("Sleep", CareSign::Sleep, 6).lasting(),
        CareKind::new("Bottle", CareSign::Bottle, 0),
    ];
    CareDay::new("Mia", kinds)
        .with_now(600)
        .with_entries([CareEntry::between(0, -120, 360), CareEntry::at(1, 540)])
}
fn brew() -> PourOver {
    let steps = [
        PourStep::new("Bloom", 0., 10., 50.),
        PourStep::new("Second pour", 30., 40., 150.),
    ];
    PourOver::new("Cup", 60., steps)
}
fn squat() -> BarbellLoad {
    BarbellLoad::new("Squat", 82.5).with_sets([5, 5, 5])
}
fn run() -> RunSplits {
    let split = RunSplit::new;
    let splits = [split(320., 40.), split(300., 60.), split(310., 50.)];
    RunSplits::new("Run", 30., splits)
}
fn guitar() -> PitchTuner {
    PitchTuner::new("Guitar").with_strings(TunerString::guitar())
}
fn old() -> GlanceState {
    GlanceState::Stale("12 min ago".into())
}
fn none() -> GlanceState {
    GlanceState::Missing("No reading yet".into())
}

#[test]
fn every_state_stands_right_in_every_size() {
    type Make = fn() -> Box<dyn Fn(GlanceSize) -> Box<dyn Widget>>;
    macro_rules! cards {
        ($($card:expr),* $(,)?) => {
            [$((|| Box::new(|size| Box::new($card.with_size(size)) as Box<dyn Widget>)) as Make),*]
        };
    }
    let all = cards![
        night().with_now(1200),
        BedtimeDial::new("Short", 0, 0),
        BedtimeDial::new("Long", 600, 590).with_now(65_000),
        night().with_state(none()),
        pressure(),
        PressureLog::new("Nothing", []),
        PressureLog::new("One", [PressureReading::new(f32::NAN, 300., "Now")]),
        PressureLog::new(
            "Many",
            (0..90).map(|i| PressureReading::new(120. + (i % 9) as f32, 80., "Then"))
        )
        .with_ranges(60.0..=80., 90.0..=120.),
        cycle(),
        cycle().with_state(none()),
        CycleRing::new("Long", 60, 60),
        CycleRing::new("Short", 2, 1).with_notes(["One", "Two", "Three", "Four"]),
        mood(),
        mood().with_mood(0.),
        mood().with_mood(1.),
        MoodDay::new("Plain").with_mood(f32::NAN),
        care(),
        CareDay::new("Nothing", []),
        care().with_state(old()),
        SpiritLevel::new("Shelf").with_tilt([f32::NAN, 170.]),
        SpiritLevel::new("Shelf"),
        SpiritLevel::new("Shelf").with_state(none()),
        brew(),
        brew().with_elapsed(20.),
        brew()
            .with_trace([(0., 0.), (5., 80.), (f32::NAN, 1.)])
            .with_elapsed(35.),
        brew().with_elapsed(99.),
        PourOver::new("Nothing", f32::NAN, []),
        squat(),
        squat().with_done(3),
        BarbellLoad::new("Bar", 0.),
        BarbellLoad::new("Heavy", 5000.).with_sets([1; 9]),
        BarbellLoad::new("Pounds", 225.).with_bar(45., [45., 25., 10., 5., 2.5]),
        MuscleMap::new("Week").with_load(Muscle::LowerBack, 0.4, "Today"),
        MuscleMap::new("Week").with_state(none()),
        run(),
        RunSplits::new("Nothing", 0., []),
        RunSplits::new("Long", 0., (0..42).map(|i| RunSplit::new(300., i as f32))),
        Metronome::new("Metronome", 60).with_bar(12),
        Metronome::new("Metronome", 900).with_state(old()),
        guitar(),
        PitchTuner::new("Any"),
        guitar().with_state(none()),
    ];
    for (n, make) in all.into_iter().enumerate() {
        for size in GlanceSize::ALL {
            for theme in [Theme::default_light(), Theme::default_dark()] {
                for compact in [false, true] {
                    let mut h = host(make()(size), size, theme.clone(), compact);
                    let found = h.audit();
                    assert!(found.is_empty(), "{n} {size:?} {compact}: {found:#?}");
                    h.render();
                }
            }
        }
    }
}

#[test]
fn a_card_at_rest_asks_for_no_frames() {
    let mut brews = brew();
    brews.set_running(true);
    let mut beats = Metronome::new("Beat", 96);
    beats.set_running(true);
    let mut low = guitar();
    low.set_pitch(Some(109.));
    let mut right = guitar();
    right.set_pitch(Some(110.));
    let cards: [(&str, bool, Box<dyn Widget>); 14] = [
        ("night", false, Box::new(night())),
        ("pressure", false, Box::new(pressure())),
        ("cycle", false, Box::new(cycle())),
        ("no mood", false, Box::new(mood())),
        ("care", false, Box::new(care())),
        ("level", false, Box::new(SpiritLevel::new("Shelf"))),
        ("coffee waits", false, Box::new(brew())),
        ("coffee runs", true, Box::new(brews)),
        ("squat", false, Box::new(squat())),
        ("run", false, Box::new(run())),
        ("beat rests", false, Box::new(Metronome::new("Beat", 96))),
        ("beats", true, Box::new(beats)),
        ("too low", true, Box::new(low)),
        ("right", false, Box::new(right)),
    ];
    for (name, lives, card) in cards {
        assert_eq!(large(card).is_tick_armed(), lives, "{name}");
    }
}

#[test]
fn a_night_is_pulled_at_both_ends_and_as_a_whole() {
    let mut h = large(night());
    assert_eq!(h.widget.length(), 495);
    // From 7 o'clock to 6 o'clock, which is a quarter of the way round.
    let bounds = place(&mut h, "Up");
    let bed = place(&mut h, "In bed");
    let from = bounds.center();
    pull(&mut h, from, Point::new(from.x + 3., from.y - 26.));
    let [bed_at, up] = h.widget.take_change().expect("the end was pulled");
    assert_eq!(bed_at, 22 * 60 + 45);
    assert!((355..=375).contains(&up) && up % 5 == 0, "{up}");
    assert_eq!(h.widget.take_change(), None);
    // The keyboard moves one end; the whole night keeps its length.
    act(&mut h, "In bed", AccessAction::Increment);
    assert_eq!(h.widget.take_change(), Some([22 * 60 + 50, up]));
    let long = h.widget.length();
    act(&mut h, "Whole night", AccessAction::SetValueNumber(60.));
    assert_eq!(h.widget.night()[0], 60);
    assert_eq!(h.widget.length(), long);
    // Pulled past the other end, a short night is left, and it never turns around.
    let at = place(&mut h, "In bed").center();
    pull(&mut h, at, Point::new(at.x, bed.y + 170.));
    assert!(h.widget.length() >= 180);
}

#[test]
fn escape_gives_the_night_back() {
    let mut h = large(night());
    let from = place(&mut h, "Up").center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&Event::PointerDown {
        pos: from,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerMove(Point::new(from.x, from.y + 60.)));
    assert_ne!(h.widget.night()[1], 420);
    h.dispatch(&Event::KeyDown {
        key: Key::Escape,
        modifiers,
        keypad: false,
    });
    assert_eq!(h.widget.night(), [1365, 420]);
    assert_eq!(h.widget.take_change(), None);
}

#[test]
fn a_person_looks_back_at_a_reading_and_asks_for_a_new_one() {
    let mut h = large(pressure());
    assert_eq!(h.widget.shown(), Some(1));
    assert!(hears(&mut h, "118/76 mmHg"));
    act(&mut h, "Pressure", AccessAction::Decrement);
    assert_eq!(h.widget.shown(), Some(0));
    assert!(hears(&mut h, "131/86"));
    let r = place(&mut h, "Pressure");
    // The second of five columns.
    let at = Point::new(r.x + r.width * 0.3, r.center().y);
    pull(&mut h, at, at);
    assert_eq!(h.widget.shown(), Some(1));
    click(&mut h, "Add a reading");
    assert!(h.widget.take_add() && !h.widget.take_add());
    // Values in the wrong order are put right.
    let turned = PressureReading::new(70., 120., "Now");
    assert_eq!((turned.high, turned.low), (120., 70.));
}

#[test]
fn notes_belong_to_the_day_that_is_shown_and_not_to_a_day_to_come() {
    let mut h = large(cycle());
    click(&mut h, "Tired");
    assert_eq!(h.widget.take_changes(), [(12, 1, true)]);
    act(&mut h, "Day", AccessAction::Decrement);
    assert_eq!(h.widget.shown(), 11);
    click(&mut h, "Cramps");
    click(&mut h, "Cramps");
    assert_eq!(h.widget.take_changes(), [(11, 0, true), (11, 0, false)]);
    act(&mut h, "Day", AccessAction::SetValueNumber(20.));
    let tree = h.accessibility_tree();
    let note = tree.iter().find(|n| n.label == "Tired").unwrap();
    assert!(note.states.disabled, "nobody knows how day 20 will be");
    // Round the ring: the last day comes before the first.
    act(&mut h, "Day", AccessAction::SetValueNumber(1.));
    act(&mut h, "Day", AccessAction::Decrement);
    assert_eq!(h.widget.shown(), 28);
}

#[test]
fn a_mood_is_saved_with_its_reasons_only_when_there_is_one() {
    let mut h = large(mood());
    let tree = h.accessibility_tree();
    let save = tree.iter().find(|n| n.label == "Save").unwrap();
    assert!(save.states.disabled);
    act(&mut h, "Mood", AccessAction::SetValueNumber(80.));
    click(&mut h, "Friends");
    click(&mut h, "Save");
    let entry = h.widget.take_entry().expect("it was saved");
    assert!((entry.mood - 0.8).abs() < 0.01);
    assert_eq!(entry.reasons, [1]);
    // A change afterwards can be saved again.
    act(&mut h, "Mood", AccessAction::Decrement);
    click(&mut h, "Save");
    assert!(h.widget.take_entry().is_some());
}

#[test]
fn one_tap_writes_down_and_the_next_one_ends_a_sleep() {
    let mut h = large(care());
    click(&mut h, "Bottle");
    click(&mut h, "Sleep");
    assert!(hears(&mut h, "Sleep for 0 min"));
    h.widget.set_now(645);
    h.layout();
    assert!(hears(&mut h, "Sleep for 45 min"));
    click(&mut h, "Sleep");
    assert_eq!(
        h.widget.take_events(),
        [CareEvent::Now(1), CareEvent::Began(0), CareEvent::Ended(0)]
    );
    assert_eq!(
        h.widget.entries().last(),
        Some(&CareEntry::between(0, 600, 645))
    );
}

#[test]
fn the_level_says_once_that_it_is_level_and_takes_a_new_zero() {
    let mut h = large(SpiritLevel::new("Shelf").with_tilt([2., -1.]));
    assert!(hears(&mut h, "Right side low"));
    h.widget.set_tilt([0.2, 0.1]);
    assert!(h.widget.take_level() && !h.widget.take_level());
    h.widget.set_tilt([0.1, 0.1]);
    assert!(!h.widget.take_level(), "it did not leave");
    h.widget.set_tilt([3., 0.]);
    h.layout();
    click(&mut h, "Set zero");
    assert!(h.widget.is_level());
    click(&mut h, "Reset");
    assert_eq!(h.widget.tilt(), [3., 0.]);
}

#[test]
fn coffee_goes_through_its_pours_also_without_motion() {
    for mut h in [large(brew()), still(brew())] {
        click(&mut h, "Start");
        pass(&mut h, 5.);
        assert!(hears(&mut h, "Bloom to 50 g"));
        h.widget.set_poured(Some(30.));
        pass(&mut h, 10.);
        assert!(hears(&mut h, "Let it drain"));
        click(&mut h, "Pause");
        pass(&mut h, 60.);
        assert!(!h.widget.is_finished());
        click(&mut h, "Start");
        pass(&mut h, 50.);
        assert!(h.widget.is_finished() && hears(&mut h, "Enjoy"));
        use PourEvent::{Finished, Pour, Running};
        assert_eq!(
            h.widget.take_events(),
            [
                Running(true),
                Pour(0),
                Running(false),
                Running(true),
                Pour(1),
                Finished
            ]
        );
        assert!(!h.is_tick_armed());
    }
}

#[test]
fn the_plates_always_add_up_to_the_weight() {
    for i in 0..200 {
        let load = BarbellLoad::new("Bar", 17. + i as f32 * 1.3);
        let sum: f32 = load.side().iter().sum();
        assert!((load.weight() - 20. - sum * 2.).abs() < 0.02);
    }
    let mut h = large(squat());
    assert_eq!(h.widget.side(), [25., 5., 1.25]);
    click(&mut h, "More weight");
    assert_eq!(h.widget.weight(), 85.);
    click(&mut h, "Set 1 of 3, 5 reps");
    assert_eq!(
        h.widget.take_events(),
        [BarbellEvent::Weight(85.), BarbellEvent::Set(0, true)]
    );
    // Plates that are not there cannot be put on.
    let few = BarbellLoad::new("Bar", 47.).with_bar(20., [10., 5.]);
    assert_eq!((few.weight(), few.side()), (50., vec![10., 5.]));
}

#[test]
fn a_finger_finds_a_muscle_on_either_side_of_the_body() {
    let week = MuscleMap::new("Week").with_load(Muscle::Quads, 0.9, "Yesterday");
    let mut h = large(week);
    assert_eq!(h.widget.shown(), Muscle::Quads);
    let r = place(&mut h, "Muscle");
    let step = (r.height / 100.).min(r.width / 100.);
    let at = |x: f32, y: f32| {
        let top = r.y + (r.height - step * 100.) * 0.5;
        Point::new(r.center().x + x * step, top + y * step)
    };
    for (pos, muscle) in [
        (at(-27. + 5., 25.), Muscle::Chest),
        (at(-27. - 15., 34.), Muscle::Biceps),
        (at(-27. + 8., 33.), Muscle::Obliques),
        (at(-27. - 9., 60.), Muscle::Quads),
        (at(27. + 1., 28.), Muscle::UpperBack),
        (at(27. - 7., 35.), Muscle::Lats),
        (at(27. + 2.5, 45.), Muscle::LowerBack),
        (at(27. + 5., 55.), Muscle::Glutes),
        (at(27. - 6., 68.), Muscle::Hamstrings),
        (at(27. - 15., 34.), Muscle::Triceps),
    ] {
        pull(&mut h, pos, pos);
        assert_eq!(h.widget.shown(), muscle);
    }
    // Beside the body nothing is meant.
    let beside = at(-1., 90.);
    pull(&mut h, beside, beside);
    assert_eq!(h.widget.shown(), Muscle::Triceps);
    // The muscle below the pointer shows that it can be pressed, before anyone presses.
    let mut seen = |x: f32, y: f32| {
        h.dispatch(&Event::PointerMove(at(x, y)));
        h.render().data
    };
    let (chest, belly) = (seen(-22., 27.), seen(-24.5, 34.));
    assert!(chest != belly);
    h.widget.add_load(Muscle::Triceps, 9.);
    h.layout();
    assert!(hears(&mut h, "Triceps") && h.widget.load(Muscle::Triceps) == 1.);
}

#[test]
fn a_split_says_its_pace_and_the_fastest_comes_first() {
    let mut h = large(run());
    assert_eq!((h.widget.shown(), h.widget.distance()), (1, 3.));
    act(&mut h, "Run", AccessAction::Increment);
    assert!(hears(&mut h, "3.0 km"));
    let r = place(&mut h, "Run");
    let at = Point::new(r.x + r.width * 0.15, r.center().y);
    pull(&mut h, at, at);
    assert_eq!(h.widget.shown(), 0);
}

#[test]
fn the_metronome_keeps_time_with_and_without_motion() {
    for reduced in [false, true] {
        let beat = Metronome::new("Beat", 120).with_bar(3);
        let mut h = if reduced { still(beat) } else { large(beat) };
        click(&mut h, "Start");
        for _ in 0..600 {
            h.dispatch(&Event::Tick { dt_ms: 16.7 });
        }
        // Ten seconds at 120 are twenty beats and the first one.
        let beats = h.widget.take_beats();
        assert!((20..=21).contains(&beats.len()), "{}", beats.len());
        for (i, beat) in beats.iter().enumerate() {
            assert_eq!((beat.number, beat.first), (i % 3, i % 3 == 0));
            assert!(beat.late < 0.05, "{}", beat.late);
        }
        click(&mut h, "Stop");
        assert!(!h.widget.is_running());
    }
}

#[test]
fn a_tempo_is_tapped_pulled_or_typed() {
    let mut h = large(Metronome::new("Beat", 96));
    for _ in 0..5 {
        click(&mut h, "Tap");
        for _ in 0..50 {
            h.dispatch(&Event::Tick { dt_ms: 10. });
        }
    }
    let tapped = h.widget.tempo();
    assert!((116..=124).contains(&tapped), "{tapped}");
    assert!(h.widget.take_change().is_some());
    // The keyboard goes by one, and the weight is slow at the top.
    act(&mut h, "Tempo", AccessAction::SetValueNumber(90.));
    act(&mut h, "Tempo", AccessAction::Increment);
    assert_eq!(h.widget.tempo(), 91);
    let r = place(&mut h, "Tempo");
    let from = r.center();
    pull(&mut h, from, Point::new(from.x, r.y));
    assert_eq!(h.widget.tempo(), 40);
    click(&mut h, "3/4");
    assert_eq!(h.widget.bar(), 3);
}

#[test]
fn the_tuner_names_the_note_and_the_way_to_it() {
    let mut any = PitchTuner::new("Any");
    for (hertz, note, cents) in [
        (440., "A4", 0),
        (261.63, "C4", 0),
        (246.94, "B3", 0),
        (27.5, "A0", 0),
        (452., "A4", 47),
        (4186., "C8", 0),
    ] {
        any.set_pitch(Some(hertz));
        assert_eq!(any.note(), note);
        assert!((any.cents().unwrap() - cents).abs() <= 1, "{hertz}");
    }
    let mut h = large(guitar());
    assert!(hears(&mut h, "Play a note"));
    h.widget.set_pitch(Some(109.));
    h.layout();
    assert!(hears(&mut h, "Too low") && !h.widget.take_right());
    h.widget.set_pitch(Some(110.));
    assert!(h.widget.take_right() && !h.widget.take_right());
    // A person holds on to a string that is far off.
    click(&mut h, "D3");
    assert_eq!((h.widget.string(), h.widget.note()), (Some(2), "D3".into()));
    assert!(h.widget.cents().unwrap() < -400);
    click(&mut h, "D3");
    assert_eq!(h.widget.string(), Some(1));
    for bad in [f32::NAN, 0., -4., f32::INFINITY] {
        h.widget.set_pitch(Some(bad));
        assert_eq!(h.widget.cents(), None);
    }
}

#[test]
fn many_strings_and_sets_stay_large_enough_for_a_finger_on_a_small_phone() {
    let notes = ["G2", "A2", "B2", "C3", "D3", "E3", "F3", "G3"];
    let many = notes.map(|n| TunerString::new(n, 110.));
    let mut tuner = HeadlessHost::new(
        PitchTuner::new("Lyre")
            .with_strings(many)
            .with_size(GlanceSize::Large),
        Theme::default_dark(),
        320,
        390,
        1.,
        true,
    );
    assert!(tuner.audit().is_empty(), "{:#?}", tuner.audit());
    let sets = BarbellLoad::new("Squat", 100.).with_sets([5; 6]);
    let mut bar = HeadlessHost::new(
        sets.with_size(GlanceSize::Large),
        Theme::default_dark(),
        320,
        390,
        1.,
        true,
    );
    assert!(bar.audit().is_empty(), "{:#?}", bar.audit());
}
