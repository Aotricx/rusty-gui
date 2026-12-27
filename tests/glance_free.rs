//! The glance cards for free time, and three of the home and the body that live like them: what a
//! person does with them, and what they say.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};
use std::time::Duration;

/// A card alone in a window of its size.
fn host<W: Widget>(card: W, size: GlanceSize) -> HeadlessHost<W> {
    with_theme(card, size, Theme::default_dark())
}
fn with_theme<W: Widget>(card: W, size: GlanceSize, theme: Theme) -> HeadlessHost<W> {
    let ideal = size.ideal_size();
    let (w, h) = (ideal.width as u32, ideal.height as u32);
    let mut host = HeadlessHost::new(card, theme, w, h, 1., false).with_padding(Insets::all(0.));
    host.layout();
    host
}
fn still() -> Theme {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    theme
}
fn large<W: Widget>(card: W) -> HeadlessHost<W> {
    host(card, GlanceSize::Large)
}
/// Lets this much time go by, a tenth of a second at a time.
fn pass<W: Widget>(h: &mut HeadlessHost<W>, seconds: f32) {
    for _ in 0..(seconds * 10.).round() as u32 {
        h.dispatch(&Event::Tick { dt_ms: 100. });
    }
    h.layout();
}
fn hears<W: Widget>(h: &mut HeadlessHost<W>, words: &str) -> bool {
    let tree = h.accessibility_tree();
    tree.iter().any(|n| n.label.contains(words))
}
fn click<W: Widget>(h: &mut HeadlessHost<W>, name: &str) {
    h.click_on(name).unwrap();
    h.layout();
}
fn can<W: Widget>(h: &mut HeadlessHost<W>, name: &str) -> bool {
    let tree = h.accessibility_tree();
    tree.iter().any(|n| n.label == name && !n.states.disabled)
}

fn s(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn plants() -> PlantCare {
    PlantCare::new([
        HousePlant::new("Monstera", PlantKind::Leafy, 54.),
        HousePlant::new("Fern", PlantKind::Fern, 16.),
        HousePlant::new("Cactus", PlantKind::Cactus, None),
    ])
}
fn sky() -> SkyTonight {
    let station = SkyObject::new(
        SkyKind::Station,
        "Space station",
        21 * 60 + 42,
        21 * 60 + 47,
    );
    SkyTonight::new(
        17 * 60 + 30,
        6 * 60 + 40,
        [
            SkyObject::new(SkyKind::Planet, "Jupiter", 16 * 60, 5 * 60).with_height(62.),
            SkyObject::new(SkyKind::Red, "Mars", 2 * 60, 12 * 60).with_height(40.),
            station.with_note("West to north"),
        ],
    )
    .with_now(21 * 60)
}
fn print() -> PrintJob {
    PrintJob::new("Vase", 200)
        .with_stage(PrintStage::Printing)
        .with_layer(100)
        .with_left(48)
}
fn drums() -> DrumPads {
    DrumPads::new(
        "Studio",
        [
            DrumPad::new("Kick", 1).with_steps([0, 8]),
            DrumPad::new("Snare", 4),
            DrumPad::new("Hat", 2),
            DrumPad::new("Bell", 7),
        ],
    )
    .with_tempo(60.)
}
fn boat() -> SailingCard {
    SailingCard::new("Blue Heron", 6.2)
        .with_wind(48., 14.)
        .with_heading(215.)
        .with_depth(8.4, 3.)
}
fn shot() -> EspressoShot {
    let recipes = [
        ShotRecipe::new("Ristretto", 24.),
        ShotRecipe::new("Espresso", 36.),
    ];
    EspressoShot::new("Kitchen", recipes).with_recipe(1)
}
fn robot() -> RobotVacuum {
    RobotVacuum::new(
        "Robot",
        [
            CleanRoom::new("Living room", Rect::new(0., 0., 8., 4.)),
            CleanRoom::new("Hall", Rect::new(0., 4., 6., 2.)),
            CleanRoom::new("Closet", Rect::new(6., 4., 2., 1.)),
        ],
    )
    .with_dock(Point::new(0.3, 5.7))
}
fn sprints() -> IntervalTraining {
    IntervalTraining::rounds("Sprints", 2, ("Sprint", s(4)), ("Rest", s(2)))
}

#[test]
fn every_state_stands_right_in_every_size_and_says_what_is_wrong() {
    type Make = fn() -> Box<dyn Fn(GlanceSize) -> Box<dyn Widget>>;
    macro_rules! cards {
        ($($card:expr),* $(,)?) => {
            [$((|| Box::new(|size| Box::new($card.with_size(size)) as Box<dyn Widget>)) as Make),*]
        };
    }
    let all = cards![
        plants(),
        PlantCare::new([]),
        PlantCare::new((0..9).map(|i| {
            HousePlant::new(format!("A long name for plant {i}"), PlantKind::Blades, 90.)
        })),
        sky().with_now(12 * 60),
        sky().with_now(21 * 60 + 44).with_clouds(1.),
        SkyTonight::new(0, 0, []),
        PrintJob::new("A lamp with a very long name", 0),
        print().with_stage(PrintStage::Heating),
        print().with_stage(PrintStage::Fault("Filament is empty".into())),
        print().with_shape(PrintShape::Outline(vec![f32::NAN, 0.4, 9.])),
        DrumPads::new("Empty", []),
        DrumPads::new("One", [DrumPad::new("A pad with a long name", 99)]),
        drums().with_playing(true),
        boat().with_depth(1., 3.),
        boat().with_stage(SailStage::Anchored),
        SailingCard::new("Blue Heron", f32::NAN).with_wind(f32::NAN, f32::INFINITY),
        shot().with_stage(EspressoStage::Off),
        shot().with_stage(EspressoStage::Heating(f32::NAN)),
        shot()
            .with_stage(EspressoStage::Brewing)
            .with_shot(9., None),
        shot().with_stage(EspressoStage::Fault("Fill the tank".into())),
        EspressoShot::new("Kitchen", []).with_stage(EspressoStage::Ready),
        robot().with_chosen([0, 2, 9]),
        robot().with_stage(VacuumStage::Fault("Stuck".into())),
        RobotVacuum::new("Robot", []).with_way([Point::new(f32::NAN, 1.)]),
        sprints(),
        sprints().with_elapsed(s(99)),
        IntervalTraining::new("Nothing", []),
    ];
    for (n, make) in all.into_iter().enumerate() {
        for size in GlanceSize::ALL {
            for theme in [Theme::default_light(), Theme::default_dark()] {
                for compact in [false, true] {
                    let ideal = size.ideal_size();
                    let (w, h) = (ideal.width as u32, ideal.height as u32);
                    let card = make()(size);
                    let mut h = HeadlessHost::new(card, theme.clone(), w, h, 1., compact)
                        .with_padding(Insets::all(0.));
                    let found = h.audit();
                    assert!(found.is_empty(), "{n} {size:?} {compact}: {found:#?}");
                    h.render();
                }
            }
        }
    }
    let empty = PrintStage::Fault("Filament is empty".into());
    assert!(hears(
        &mut large(print().with_stage(empty)),
        "Filament is empty"
    ));
}

#[test]
fn a_card_at_rest_asks_for_no_frames_and_reduced_motion_stands_still() {
    let cards: [(&str, bool, Box<dyn Widget>); 14] = [
        ("print", true, Box::new(print())),
        (
            "paused print",
            false,
            Box::new(print().with_stage(PrintStage::Paused)),
        ),
        (
            "no printer",
            false,
            Box::new(print().with_state(GlanceState::Offline("Away".into()))),
        ),
        ("drums", false, Box::new(drums())),
        (
            "anchored",
            false,
            Box::new(
                boat()
                    .with_stage(SailStage::Anchored)
                    .with_state(GlanceState::Stale("Old".into())),
            ),
        ),
        ("sails", true, Box::new(boat())),
        (
            "ready",
            false,
            Box::new(shot().with_stage(EspressoStage::Ready)),
        ),
        (
            "brews",
            true,
            Box::new(shot().with_stage(EspressoStage::Brewing)),
        ),
        ("docked", false, Box::new(robot())),
        ("not begun", false, Box::new(sprints())),
        (
            "well",
            false,
            Box::new(PlantCare::new([HousePlant::new(
                "Fern",
                PlantKind::Fern,
                50.,
            )])),
        ),
        (
            "old sky",
            false,
            Box::new(sky().with_state(GlanceState::Stale("Old".into()))),
        ),
        (
            "no training",
            false,
            Box::new(sprints().with_elapsed(s(99))),
        ),
        (
            "stuck",
            false,
            Box::new(robot().with_stage(VacuumStage::Fault("Stuck".into()))),
        ),
    ];
    for (name, lives, card) in cards {
        let h = large(card);
        assert_eq!(h.is_tick_armed(), lives, "{name}");
    }
    let calm: [Box<dyn Widget>; 5] = [
        Box::new(print()),
        Box::new(boat()),
        Box::new(shot().with_stage(EspressoStage::Brewing)),
        Box::new(robot().with_stage(VacuumStage::Cleaning)),
        Box::new(sky()),
    ];
    for card in calm {
        let h = with_theme(card, GlanceSize::Large, still());
        assert!(!h.is_tick_armed());
    }
}

#[test]
fn the_thirsty_plant_is_on_the_card_until_it_got_water() {
    let mut h = large(plants());
    assert_eq!(h.widget.shown(), Some(1));
    assert!(hears(&mut h, "Fern, Thirsty"));
    click(&mut h, "Water it");
    assert_eq!(h.widget.take_watered(), Some(1));
    // The water falls once, and then nothing moves.
    pass(&mut h, 8.);
    assert!(!h.is_tick_armed());
    assert!(!hears(&mut h, "Thirsty"));

    // Another one is chosen with the finger or with the keyboard.
    click(&mut h, "Monstera, All is well, Moisture 54 %");
    assert_eq!(h.widget.shown(), Some(0));
    h.press_key(Key::ArrowRight);
    h.layout();
    assert_eq!(h.widget.shown(), Some(1));
    // The sensor has the last word.
    h.widget.set_moisture(1, Some(12.));
    h.layout();
    assert!(hears(&mut h, "Fern, Thirsty"));
}

#[test]
fn a_look_at_later_tonight_goes_back_to_now() {
    let mut h = large(sky());
    assert_eq!(h.widget.next(), Some(("Space station", 21 * 60 + 42)));
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.looked_at(), Some(21 * 60 + 10));
    h.press_key(Key::End);
    assert_eq!(h.widget.looked_at(), Some(6 * 60 + 40));
    h.layout();
    click(&mut h, "Now");
    assert_eq!(h.widget.looked_at(), None);
    assert!(!can(&mut h, "Now"));

    // The clock goes on, over midnight too.
    h.widget.set_now(21 * 60 + 44);
    h.layout();
    assert!(hears(&mut h, "Now"));
    h.widget.set_now(30);
    h.layout();
    assert_eq!(h.widget.next(), Some(("Mars", 2 * 60)));
}

#[test]
fn a_print_waits_and_goes_on() {
    let mut h = large(print());
    assert!(hears(&mut h, "50 %"));
    click(&mut h, "Pause");
    assert_eq!(h.widget.take_change(), Some(false));
    assert_eq!(h.widget.stage(), &PrintStage::Paused);
    click(&mut h, "Continue");
    assert_eq!(h.widget.take_change(), Some(true));

    // Nothing can be pressed on one that is not connected.
    h.widget.set_state(GlanceState::Offline("Away".into()));
    h.layout();
    assert!(!can(&mut h, "Pause"));
}

#[test]
fn a_pad_sounds_when_a_finger_touches_it_and_each_finger_plays() {
    let mut h = large(drums());
    let tree = h.accessibility_tree();
    let place = |name: &str| tree.find_by_name(name).unwrap().bounds.center();
    let touch = |id, phase, pos| Event::Touch { id, phase, pos };
    use TouchPhase::{Ended, Moved, Started};
    h.dispatch(&touch(1, Started, place("Kick")));
    assert_eq!(h.widget.take_hits(), [0]);
    h.dispatch(&touch(2, Started, place("Hat")));
    h.dispatch(&touch(1, Ended, place("Kick")));
    // The second finger slides on to another pad.
    h.dispatch(&touch(2, Moved, place("Bell")));
    h.dispatch(&touch(2, Moved, place("Bell")));
    h.dispatch(&touch(2, Ended, place("Bell")));
    assert_eq!(h.widget.take_hits(), [2, 3]);

    // With the mouse it sounds with the press and not again with the release.
    click(&mut h, "Snare");
    assert_eq!(h.widget.take_hits(), [1]);
    // The arrows go on without a sound.
    h.press_key(Key::ArrowLeft);
    assert!(h.widget.take_hits().is_empty());
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_hits(), [0]);
    // The light goes out.
    pass(&mut h, 1.);
    assert!(!h.is_tick_armed());
}

#[test]
fn the_loop_plays_and_takes_in_what_is_struck() {
    // Also with reduced motion: the music goes on.
    for theme in [Theme::default_dark(), still()] {
        let mut h = with_theme(drums(), GlanceSize::Large, theme);
        click(&mut h, "Play");
        assert_eq!(h.widget.take_hits(), [0]);
        // At 60 beats in a minute a step is a quarter of a second.
        pass(&mut h, 2.1);
        assert_eq!(h.widget.take_hits(), [0]);
        assert!(!h.widget.take_changed());
        click(&mut h, "Record");
        assert!(h.widget.is_recording());
        h.widget.hit(1);
        assert_eq!(h.widget.take_hits(), [1]);
        assert!(h.widget.take_changed());
        assert_eq!(
            h.widget.steps(1).unwrap().iter().position(|on| *on),
            Some(8)
        );
        // It comes again one round later.
        pass(&mut h, 4.);
        assert_eq!(h.widget.take_hits(), [0, 0, 1]);
        click(&mut h, "Stop");
        assert!(!h.widget.is_recording());
        click(&mut h, "Clear");
        assert!(h.widget.steps(0).unwrap().iter().all(|on| !on));
        assert!(!can(&mut h, "Clear"));
    }
}

#[test]
fn a_boat_warns_of_shallow_water_and_keeps_a_place() {
    let mut h = large(boat());
    assert!(hears(&mut h, "Close-hauled"));
    h.widget.set_depth(2.4);
    h.layout();
    assert!(h.widget.is_shallow() && hears(&mut h, "Shallow water"));
    click(&mut h, "Mark this place");
    assert!(h.widget.take_marked() && !h.widget.take_marked());
    // The wind from the other side is the same point of sail.
    for (angle, words) in [
        (-48., "Close-hauled"),
        (312., "Close-hauled"),
        (180., "Running"),
        (-180., "Running"),
        (3., "Into the wind"),
    ] {
        let mut h = large(boat().with_wind(angle, 14.));
        assert!(hears(&mut h, words), "{angle}");
    }
}

#[test]
fn a_shot_is_started_and_stopped_by_the_app() {
    let mut h = large(shot());
    click(&mut h, "Switch on");
    assert_eq!(h.widget.take_change(), Some(EspressoChange::SwitchOn));
    // It stays as it was until the machine answers.
    assert_eq!(h.widget.stage(), &EspressoStage::Off);
    h.widget.set_stage(EspressoStage::Heating(0.4));
    h.layout();
    assert!(!can(&mut h, "Brew"));
    h.widget.set_stage(EspressoStage::Ready);
    h.layout();
    click(&mut h, "Ristretto");
    assert_eq!(h.widget.take_change(), Some(EspressoChange::Recipe(0)));
    click(&mut h, "Brew");
    assert_eq!(h.widget.take_change(), Some(EspressoChange::Brew(true)));
    h.widget.set_stage(EspressoStage::Brewing);
    h.widget.set_shot(12., 14.2);
    h.layout();
    assert!(hears(&mut h, "14.2 g of 24 g") && !can(&mut h, "Espresso"));
    // Without a scale the time counts.
    h.widget.set_shot(12., None);
    h.layout();
    assert!(hears(&mut h, "12 s") && !hears(&mut h, " g"));
    click(&mut h, "Stop");
    assert_eq!(h.widget.take_change(), Some(EspressoChange::Brew(false)));
}

#[test]
fn a_robot_cleans_the_rooms_that_were_chosen() {
    let mut h = large(robot());
    click(&mut h, "Hall");
    click(&mut h, "Closet");
    click(&mut h, "Hall");
    assert_eq!(h.widget.chosen(), [2]);
    click(&mut h, "Clean");
    let change = h.widget.take_change();
    assert_eq!(change, Some(VacuumChange::Clean(vec![2])));
    // While it is out the rooms stay as they are.
    h.layout();
    assert!(!can(&mut h, "Hall"));
    h.widget.go_to(Point::new(3., 2.));
    h.layout();
    assert!(hears(&mut h, "Living room"));
    click(&mut h, "Pause");
    assert_eq!(h.widget.take_change(), Some(VacuumChange::Pause));
    click(&mut h, "Go home");
    assert_eq!(h.widget.take_change(), Some(VacuumChange::GoHome));
}

#[test]
fn a_small_room_is_large_enough_for_a_finger() {
    let ideal = GlanceSize::Large.ideal_size();
    let (w, h) = (ideal.width as u32, ideal.height as u32);
    let mut h = HeadlessHost::new(robot(), Theme::default_dark(), w, h, 1., true)
        .with_padding(Insets::all(0.));
    let tree = h.accessibility_tree();
    let places: Vec<_> = ["Living room", "Hall", "Closet"]
        .map(|name| tree.find_by_name(name).unwrap().bounds)
        .to_vec();
    for (i, a) in places.iter().enumerate() {
        assert!(a.width >= 44. && a.height >= 44., "{i}: {a:?}");
        for b in &places[i + 1..] {
            let wide = a.right().min(b.right()) - a.x.max(b.x);
            let high = a.bottom().min(b.bottom()) - a.y.max(b.y);
            assert!(wide <= 0.1 || high <= 0.1, "{a:?} lies on {b:?}");
        }
    }
}

#[test]
fn a_training_goes_through_its_parts_by_itself() {
    use IntervalEvent::{Finished, Part, Running};
    for theme in [Theme::default_dark(), still()] {
        let mut h = with_theme(sprints(), GlanceSize::Large, theme);
        click(&mut h, "Start");
        assert_eq!(h.widget.take_events(), [Running(true), Part(0)]);
        assert!(hears(&mut h, "Sprint, 1 of 2"));
        pass(&mut h, 4.5);
        assert_eq!(h.widget.take_events(), [Part(1)]);
        click(&mut h, "Pause");
        assert_eq!(h.widget.take_events(), [Running(false)]);
        pass(&mut h, 3.);
        assert_eq!(h.widget.part(), Some(1));
        // The next one now.
        click(&mut h, "Next");
        assert_eq!(h.widget.take_events(), [Part(2)]);
        click(&mut h, "Start");
        h.widget.take_events();
        pass(&mut h, 5.);
        assert_eq!(h.widget.take_events(), [Finished]);
        assert!(h.widget.is_finished() && hears(&mut h, "Done"));
        assert!(!h.is_tick_armed());
        // And once more from the beginning.
        click(&mut h, "Start");
        assert_eq!(h.widget.take_events(), [Running(true), Part(0)]);
    }
}

#[test]
fn a_screen_reader_does_everything_a_finger_does() {
    let mut h = large(robot());
    let id = |h: &mut HeadlessHost<RobotVacuum>, name: &str| {
        h.accessibility_tree().find_by_name(name).unwrap().id
    };
    let hall = id(&mut h, "Hall");
    h.perform_accessibility_action(hall, &AccessAction::Press);
    assert_eq!(h.widget.chosen(), [1]);
    let mut h = large(drums());
    let kick = h.accessibility_tree().find_by_name("Kick").unwrap().id;
    h.perform_accessibility_action(kick, &AccessAction::Press);
    assert_eq!(h.widget.take_hits(), [0]);
    let mut h = large(sky());
    let time = h
        .accessibility_tree()
        .iter()
        .find(|n| n.access_role == rusty_gui::AccessRole::Slider)
        .unwrap()
        .id;
    h.perform_accessibility_action(time, &AccessAction::Increment);
    assert_eq!(h.widget.looked_at(), Some(21 * 60 + 10));
}
