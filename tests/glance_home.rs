//! The glance cards about the home: what a person does with them, and where everything stands.
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{
    AccessAction,
    media::peaks,
    platform::{headless::HeadlessHost, portable::TouchFeel},
    prelude::*,
    scene::ImageData,
};
use std::{sync::Arc, time::Duration};

const SIZES: [GlanceSize; 3] = GlanceSize::ALL;

/// Lays a card out in every size, theme and way to touch it, and looks for faults.
fn everywhere<W: Widget>(make: impl Fn(GlanceSize, GlanceState) -> W) {
    everywhere_moving(false, make);
}
/// The same for a card that may move for as long as its reading is live.
fn everywhere_moving<W: Widget>(moves: bool, make: impl Fn(GlanceSize, GlanceState) -> W) {
    let states = [
        GlanceState::Live,
        GlanceState::Stale("12 min ago".into()),
        GlanceState::Offline("Not connected".into()),
        GlanceState::Missing("No reading yet".into()),
    ];
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for size in SIZES {
                for state in &states {
                    let ideal = size.ideal_size();
                    let (w, h) = (ideal.width as u32, ideal.height as u32);
                    let card = make(size, state.clone());
                    let mut host = HeadlessHost::new(card, theme.clone(), w, h, 1., compact)
                        .with_padding(Insets::all(0.));
                    let found = host.audit();
                    assert!(found.is_empty(), "{size:?} {state:?} {compact}: {found:#?}");
                    let may = moves && state.is_live();
                    let armed = host.is_tick_armed();
                    assert!(may || !armed, "{size:?} {state:?} asks for frames");
                    host.render();
                    if let Some(words) = state.words() {
                        let root = host.widget.id();
                        let tree = host.accessibility_tree();
                        let said = tree.find(root).is_some_and(|n| n.label.contains(words));
                        assert!(said, "{size:?} does not say {words:?}");
                    }
                }
            }
        }
    }
}
fn host<W: Widget>(card: W, size: GlanceSize) -> HeadlessHost<W> {
    let ideal = size.ideal_size();
    let (w, h) = (ideal.width as u32, ideal.height as u32);
    let mut host = HeadlessHost::new(card, Theme::default_dark(), w, h, 1., false)
        .with_padding(Insets::all(0.));
    host.layout();
    host
}
fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn room() -> Thermostat {
    Thermostat::new("Living room", 21.)
        .with_now(19.5)
        .with_activity(ClimateActivity::Heating)
        .with_humidity(46)
        .with_fan(false)
        .with_plan(
            [
                ClimatePeriod::new(1350, 17., "Night"),
                ClimatePeriod::new(420, 21., "Day"),
            ],
            600,
        )
}

#[test]
fn a_thermostat_stands_right_in_every_size_and_state() {
    everywhere(|size, state| room().with_size(size).with_state(state));
}

#[test]
fn the_target_changes_by_button_key_and_screen_reader() {
    for size in SIZES {
        let mut h = host(room().with_size(size), size);
        h.click_on("Warmer").unwrap();
        assert_eq!(h.widget.take_change(), Some(ThermostatChange::Target(21.5)));
        // The keyboard comes to the dome first.
        h.press_key(Key::Escape);
        let mut h = host(room().with_size(size), size);
        h.press_key(Key::Tab);
        h.press_key(Key::ArrowDown);
        assert_eq!(h.widget.take_change(), Some(ThermostatChange::Target(20.5)));
        h.press_key(Key::End);
        assert_eq!(h.widget.target(), 30.);
        let dome = h.layout().children[0].id;
        h.perform_accessibility_action(dome, &AccessAction::SetValueNumber(18.2));
        assert_eq!(h.widget.target(), 18.);
        let tree = h.accessibility_tree();
        let said = tree.find(dome).and_then(|n| n.value.clone());
        assert_eq!(said.map(|v| v.display()).as_deref(), Some("18.0°"));
    }
}

#[test]
fn a_range_given_later_keeps_the_target_the_app_gave() {
    let card = Thermostat::new("Studio", 71.).with_range(60., 86., 1.);
    assert_eq!(card.target(), 71.);
}

#[test]
fn turning_the_dome_counts_once_and_escape_takes_it_back() {
    let size = GlanceSize::Large;
    let mut h = host(room().with_size(size), size);
    let dome = h.layout().children[0].bounds;
    // The top of the dome is the middle of the scale, its left foot the lowest target.
    let top = Point::new(dome.center().x, 34.);
    let left = Point::new(dome.center().x - 94., 128.);
    h.dispatch(&down(top));
    assert_eq!(h.widget.target(), 20.);
    assert_eq!(h.widget.take_change(), None);
    h.dispatch(&Event::PointerMove(left));
    let low = h.widget.target();
    assert!(low < 12., "{low}");
    // The device answers in the middle of the drag. The hand wins.
    h.widget.set_target(28.);
    assert_eq!(h.widget.target(), low);
    h.dispatch(&up(left));
    assert_eq!(h.widget.take_change(), Some(ThermostatChange::Target(low)));
    assert_eq!(h.widget.take_change(), None);
    h.dispatch(&down(top));
    h.press_key(Key::Escape);
    h.dispatch(&up(top));
    assert_eq!(h.widget.target(), low);
    assert_eq!(h.widget.take_change(), None);
}

#[test]
fn a_finger_on_the_band_turns_it_and_one_inside_scrolls_the_page() {
    let size = GlanceSize::Large;
    let mut h = host(room().with_size(size), size);
    let touch = |id, phase, x: f32, y: f32| Event::Touch {
        id,
        phase,
        pos: Point::new(x, y),
    };
    assert!(
        !h.dispatch(&touch(1, TouchPhase::Started, 170., 120.))
            .handled
    );
    h.dispatch(&touch(1, TouchPhase::Ended, 170., 120.));
    assert!(
        h.dispatch(&touch(2, TouchPhase::Started, 170., 34.))
            .handled
    );
    assert!(h.dispatch(&touch(2, TouchPhase::Moved, 240., 66.)).handled);
    let target = h.widget.target();
    assert!(target > 24., "{target}");
    h.dispatch(&touch(2, TouchPhase::Cancelled, 240., 66.));
    assert_eq!(h.widget.target(), 21.);
}

#[test]
fn off_shows_the_room_and_takes_no_target_and_offline_takes_nothing() {
    let size = GlanceSize::Large;
    let mut h = host(room().with_size(size), size);
    h.click_on("Off").unwrap();
    assert_eq!(
        h.widget.take_change(),
        Some(ThermostatChange::Mode(ClimateMode::Off))
    );
    let _ = h.click_on("Warmer");
    assert_eq!(h.widget.take_change(), None);
    let off = GlanceState::Offline("Not connected".into());
    let mut h = host(room().with_size(size).with_state(off), size);
    let _ = h.click_on("Warmer");
    let _ = h.click_on("Fan auto");
    assert_eq!(h.widget.take_change(), None);
}

#[test]
fn the_dome_glides_and_then_asks_for_no_more_frames() {
    let size = GlanceSize::Medium;
    let mut h = host(room().with_size(size), size);
    h.widget.set_target(26.);
    h.layout();
    assert!(h.is_tick_armed());
    let mut frames = 0;
    while h.step_tick(16.).is_some() && frames < 100 {
        frames += 1;
    }
    assert!((5..40).contains(&frames), "{frames}");
    h.theme.motion.reduced = true;
    h.widget.set_target(12.);
    h.layout();
    h.step_tick(16.);
    assert!(!h.is_tick_armed());
}

fn lamp() -> RoomLight {
    RoomLight::new("Dining table", 70.)
        .with_kelvin(3000., [2200., 6500.])
        .with_scenes([
            LightScene::new("Dinner", 35.).with_kelvin(2400.),
            LightScene::new("Work", 100.).with_kelvin(5000.),
        ])
}

#[test]
fn a_lamp_stands_right_in_every_size_and_state() {
    everywhere(|size, state| lamp().with_size(size).with_state(state));
}

#[test]
fn a_lamp_switches_and_keeps_its_brightness() {
    for size in SIZES {
        let mut h = host(lamp().with_size(size), size);
        h.click_on("Light").unwrap();
        assert!(!h.widget.is_on());
        assert_eq!(h.widget.level(), 70.);
        assert_eq!(h.widget.take_changes(), [LightChange::On(false)]);
    }
}

#[test]
fn a_lamp_follows_the_hand_and_scenes_set_both() {
    let size = GlanceSize::Large;
    let mut h = host(lamp().with_size(size).with_on(false), size);
    let tree = h.accessibility_tree();
    let bar = tree.find_by_name("Brightness").unwrap().bounds;
    let far = Point::new(bar.right() - 1., bar.center().y);
    h.dispatch(&down(bar.center()));
    h.dispatch(&Event::PointerMove(far));
    // Turning it up switches it on, and many steps are one change.
    assert!(h.widget.is_on());
    assert_eq!(h.widget.take_changes(), [LightChange::Level(100.)]);
    h.press_key(Key::Escape);
    assert_eq!(h.widget.level(), 70.);
    h.widget.take_changes();
    h.click_on("Dinner").unwrap();
    assert_eq!(h.widget.take_changes(), [LightChange::Scene(0)]);
    assert_eq!((h.widget.level(), h.widget.kelvin()), (35., Some(2400.)));
    let tree = h.accessibility_tree();
    let warmth = tree.find_by_name("Warmth").unwrap().id;
    h.perform_accessibility_action(warmth, &AccessAction::Increment);
    assert_eq!(h.widget.take_changes(), [LightChange::Kelvin(2500.)]);
}

fn home() -> HomeEnergy {
    let night = EnergyReading::new(0.4)
        .with_solar(0.)
        .with_battery(40., -0.4)
        .with_grid(0.);
    let noon = EnergyReading::new(1.)
        .with_solar(5.)
        .with_battery(80., 2.5)
        .with_grid(-1.5);
    HomeEnergy::new("Home", noon).with_time(720).with_day([
        (0, night),
        (360, night),
        (720, noon),
        (1080, night),
    ])
}

#[test]
fn a_house_stands_right_in_every_size_and_state() {
    everywhere_moving(true, |size, state| home().with_size(size).with_state(state));
}

#[test]
fn a_house_names_what_feeds_it_most() {
    let house = |now| {
        let mut h = host(HomeEnergy::new("Home", now), GlanceSize::Small);
        let root = h.widget.id();
        let tree = h.accessibility_tree();
        tree.find(root).map(|n| n.label.clone()).unwrap_or_default()
    };
    let used = EnergyReading::new(2.);
    for (now, words) in [
        (used.with_solar(3.).with_grid(-1.), "From the sun"),
        (
            used.with_solar(0.5).with_battery(50., -1.5),
            "From the battery",
        ),
        (used.with_solar(0.5).with_grid(1.5), "From the grid"),
        (
            EnergyReading::new(0.).with_solar(1.).with_grid(-1.),
            "Nothing in use",
        ),
    ] {
        assert!(house(now).contains(words), "{now:?}: {}", house(now));
    }
}

#[test]
fn a_hand_goes_through_the_day_and_comes_back_to_now() {
    let size = GlanceSize::Large;
    let mut h = host(home().with_size(size), size);
    let bar = h.accessibility_tree().find_by_name("Day").unwrap().bounds;
    let six = Point::new(bar.x + bar.width * 0.26, bar.center().y);
    h.dispatch(&down(six));
    assert_eq!(h.widget.looked_at(), Some(360));
    h.dispatch(&up(six));
    assert_eq!(h.widget.looked_at(), None);
    // With the keyboard the hour stays until Escape.
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.looked_at(), Some(1080));
    let tree = h.accessibility_tree();
    let day = tree.find_by_name("Day").unwrap();
    let said = day.value.clone().unwrap().display();
    assert!(
        said.contains("6:00 PM") && said.contains("Battery 40%"),
        "{said}"
    );
    h.press_key(Key::Escape);
    assert_eq!(h.widget.looked_at(), None);
}

#[test]
fn light_runs_only_while_power_does() {
    let mut h = host(home(), GlanceSize::Medium);
    assert!(h.is_tick_armed());
    h.widget
        .set_reading(EnergyReading::new(0.).with_solar(0.).with_battery(100., 0.));
    for _ in 0..40 {
        h.dispatch(&Event::Tick { dt_ms: 20. });
    }
    h.layout();
    assert!(!h.is_tick_armed());
}

fn car() -> CarCharge {
    CarCharge::new("Family car", 62.)
        .with_plug(CarPlug::Charging)
        .with_power("11 kW")
        .with_range("248 km")
        .with_ready(400)
        .with_limit(80., [50., 100.])
}

#[test]
fn a_car_stands_right_in_every_size_and_state() {
    everywhere_moving(true, |size, state| car().with_size(size).with_state(state));
    everywhere(|size, state| {
        car()
            .with_plug(CarPlug::Unplugged)
            .with_size(size)
            .with_state(state)
    });
}

#[test]
fn charging_stops_and_starts_by_the_button() {
    for size in [GlanceSize::Medium, GlanceSize::Large] {
        let mut h = host(car().with_size(size), size);
        h.click_on("Stop charging").unwrap();
        assert_eq!(h.widget.take_change(), Some(CarChange::Charging(false)));
        h.click_on("Start charging").unwrap();
        assert_eq!(h.widget.take_change(), Some(CarChange::Charging(true)));
        // Nothing to start without a cable, and nothing to do when it is full.
        for idle in [
            car().with_plug(CarPlug::Unplugged),
            car()
                .with_plug(CarPlug::Waiting)
                .with_limit(60., [50., 100.]),
        ] {
            let mut h = host(idle.with_size(size), size);
            let _ = h.click_on("Start charging");
            assert_eq!(h.widget.take_change(), None);
        }
    }
}

#[test]
fn the_limit_counts_once_when_the_hand_lets_go() {
    let size = GlanceSize::Large;
    let mut h = host(car().with_size(size), size);
    let bar = h.accessibility_tree().find_by_name("Limit").unwrap().bounds;
    let far = Point::new(bar.right() - 1., bar.center().y);
    h.dispatch(&down(bar.center()));
    h.dispatch(&Event::PointerMove(far));
    assert_eq!(h.widget.limit(), Some(100.));
    assert_eq!(h.widget.take_change(), None);
    h.dispatch(&up(far));
    assert_eq!(h.widget.take_change(), Some(CarChange::Limit(100.)));
    // Not below what the app allows.
    h.press_key(Key::Home);
    assert_eq!(h.widget.take_change(), Some(CarChange::Limit(50.)));
    h.press_key(Key::ArrowDown);
    assert_eq!(h.widget.take_change(), None);
}

fn air(value: f64) -> AirQuality {
    AirQuality::new("Bedroom", value)
        .with_scale([
            AirBand::new("Good", 50.),
            AirBand::new("Fair", 100.),
            AirBand::new("Bad", 200.),
        ])
        .with_parts([
            AirPart::new("Fine dust", "8 µg/m³", 0.2),
            AirPart::new("CO₂", "900 ppm", 0.5),
            AirPart::new("Ozone", "24 ppb", 0.1),
        ])
        .with_advice("Air the room soon")
        .with_purifier(false)
}

#[test]
fn air_stands_right_in_every_size_and_state() {
    everywhere(|size, state| air(30.).with_size(size).with_state(state));
    everywhere_moving(true, |size, state| {
        air(180.).with_size(size).with_state(state)
    });
}

#[test]
fn a_value_belongs_to_the_step_it_does_not_exceed() {
    for (value, name) in [(0., "Good"), (50., "Good"), (50.5, "Fair"), (900., "Bad")] {
        assert_eq!(air(value).band(), Some(name), "{value}");
    }
    assert_eq!(AirQuality::new("Bedroom", 40.).band(), None);
}

#[test]
fn the_purifier_switches_and_not_while_it_is_offline() {
    for size in [GlanceSize::Medium, GlanceSize::Large] {
        let mut h = host(air(30.).with_size(size), size);
        h.click_on("Air purifier").unwrap();
        assert_eq!(h.widget.take_purifier_change(), Some(true));
        h.widget
            .set_state(GlanceState::Offline("Not connected".into()));
        h.layout();
        let _ = h.click_on("Air purifier");
        assert_eq!(h.widget.take_purifier_change(), None);
    }
}

fn washer() -> HomeAppliance {
    HomeAppliance::new(ApplianceKind::Washer, "Washer")
        .with_run(ApplianceRun::Running)
        .with_program([("Wash", 40.), ("Rinse", 20.), ("Spin", 12.)])
        .with_left(24.)
        .with_ready(1122)
        .with_fact("40°", "Cotton")
        .with_more_time(5.)
}

#[test]
fn machines_stand_right_in_every_size_and_state() {
    for kind in [ApplianceKind::Washer, ApplianceKind::Oven] {
        let make = |run, size, state| {
            let machine = HomeAppliance::new(kind, "Machine").with_run(run);
            let machine = machine.with_program([("Heat up", 10.), ("Bake", 35.)]);
            let machine = machine.with_left(18.).with_ready(1122).with_more_time(5.);
            machine.with_size(size).with_state(state)
        };
        everywhere_moving(true, |size, state| make(ApplianceRun::Running, size, state));
        for run in [ApplianceRun::Idle, ApplianceRun::Paused, ApplianceRun::Done] {
            everywhere(|size, state| make(run, size, state));
        }
    }
}

#[test]
fn the_time_left_names_the_step() {
    let mut machine = washer();
    for (left, step) in [(72., "Wash"), (32.5, "Wash"), (32., "Rinse"), (0., "Spin")] {
        machine.set_left(left);
        assert_eq!(machine.step(), Some(step), "{left}");
    }
    machine.set_run(ApplianceRun::Done);
    assert_eq!(machine.step(), None);
}

#[test]
fn a_machine_waits_goes_on_and_gets_more_time() {
    let size = GlanceSize::Large;
    let mut h = host(washer().with_size(size), size);
    h.click_on("Pause").unwrap();
    assert_eq!(
        h.widget.take_change(),
        Some(ApplianceChange::Running(false))
    );
    h.click_on("Continue").unwrap();
    assert_eq!(h.widget.take_change(), Some(ApplianceChange::Running(true)));
    h.click_on("+5 min").unwrap();
    assert_eq!(h.widget.take_change(), Some(ApplianceChange::MoreTime(5.)));
    // Done: nothing is left to press.
    h.widget.set_run(ApplianceRun::Done);
    h.layout();
    let _ = h.click_on("+5 min");
    let _ = h.click_on("Continue");
    assert_eq!(h.widget.take_change(), None);
}

fn door(lock: LockState) -> DoorLock {
    DoorLock::new("Front door", lock)
        .with_since(1362)
        .with_log([LockEntry::new(1362, "Ada locked")])
}
/// Lets time go by in small steps.
fn pass<W: Widget>(h: &mut HeadlessHost<W>, ms: u32) {
    for _ in 0..ms / 20 {
        h.dispatch(&Event::Tick { dt_ms: 20. });
    }
    h.layout();
}

#[test]
fn a_lock_stands_right_in_every_size_and_state() {
    for lock in [LockState::Locked, LockState::Unlocked, LockState::Jammed] {
        everywhere(|size, state| door(lock).with_size(size).with_state(state));
    }
    for lock in [LockState::Locking, LockState::Unlocking] {
        everywhere_moving(true, |size, state| {
            door(lock).with_size(size).with_state(state)
        });
    }
    everywhere(|size, state| {
        let open = door(LockState::Unlocked).with_open(true);
        open.with_size(size).with_state(state)
    });
}

#[test]
fn a_door_unlocks_only_after_a_whole_hold_by_hand_finger_or_key() {
    let key = |key, down| {
        let modifiers = Modifiers::default();
        if down {
            Event::KeyDown {
                key,
                modifiers,
                keypad: false,
            }
        } else {
            Event::KeyUp { key, modifiers }
        }
    };
    let touch = |phase, pos| Event::Touch { id: 3, phase, pos };
    for size in SIZES {
        for way in ["hand", "finger", "key"] {
            let mut h = host(door(LockState::Locked).with_size(size), size);
            let tree = h.accessibility_tree();
            let at = tree.find_by_name("Unlock").unwrap().bounds.center();
            let (start, end) = match way {
                "hand" => (down(at), up(at)),
                "finger" => (touch(TouchPhase::Started, at), touch(TouchPhase::Ended, at)),
                _ => {
                    h.press_key(Key::Tab);
                    (key(Key::Enter, true), key(Key::Enter, false))
                }
            };
            h.dispatch(&start);
            pass(&mut h, 600);
            h.dispatch(&end);
            pass(&mut h, 600);
            assert_eq!(h.widget.take_change(), None, "{size:?} {way} let go early");
            h.dispatch(&start);
            pass(&mut h, 1000);
            // The card waits for the lock, and what is still held does nothing more.
            assert_eq!(h.widget.take_change(), Some(LockChange::Unlock), "{way}");
            assert_eq!(h.widget.lock(), LockState::Unlocking);
            h.widget.set_lock(LockState::Unlocked);
            h.layout();
            if way == "key" {
                h.dispatch(&start);
            }
            pass(&mut h, 1200);
            h.dispatch(&end);
            assert_eq!(h.widget.take_change(), None, "{size:?} {way} went on");
        }
    }
}

#[test]
fn a_finger_unlocks_the_door_in_a_page_that_scrolls() {
    let size = GlanceSize::Medium;
    let card = shared(door(LockState::Locked).with_size(size));
    let page = Column::new()
        .push_sized(Text::new("Home"), Sizing::shrink())
        .push_sized(card.clone(), Sizing::new(Length::Fill, Length::Fixed(160.)))
        .push_sized(
            Text::new("More"),
            Sizing::new(Length::Fill, Length::Fixed(900.)),
        );
    let mut f = Finger::new(Scrollable::new(page), TouchFeel::Ios);
    let tree = f.app.host.accessibility_tree();
    let at = tree.find_by_name("Unlock").unwrap().bounds.center();
    f.down(at.x, at.y);
    f.wait(30);
    f.up();
    assert_eq!(card.borrow_mut().take_change(), None, "let go early");
    f.wait(60);
    f.down(at.x, at.y);
    f.wait(75);
    f.up();
    assert_eq!(card.borrow_mut().take_change(), Some(LockChange::Unlock));
}

#[test]
fn one_press_locks_unless_the_door_stands_open() {
    let size = GlanceSize::Medium;
    let mut h = host(door(LockState::Unlocked).with_size(size), size);
    h.click_on("Lock").unwrap();
    assert_eq!(h.widget.take_change(), Some(LockChange::Lock));
    assert_eq!(h.widget.lock(), LockState::Locking);
    let _ = h.click_on("Lock");
    assert_eq!(h.widget.take_change(), None, "asked twice");
    let mut h = host(
        door(LockState::Unlocked).with_open(true).with_size(size),
        size,
    );
    let _ = h.click_on("Lock");
    assert_eq!(h.widget.take_change(), None);
}

#[test]
fn a_screen_reader_presses_twice_and_an_offline_lock_takes_nothing() {
    let size = GlanceSize::Large;
    let mut h = host(door(LockState::Locked).with_size(size), size);
    for (name, asks) in [
        ("Unlock", None),
        ("Press again to unlock", Some(LockChange::Unlock)),
    ] {
        let id = h.accessibility_tree().find_by_name(name).unwrap().id;
        h.perform_accessibility_action(id, &AccessAction::Press);
        assert_eq!(h.widget.take_change(), asks, "{name}");
    }
    // The first press is forgotten after a while.
    let mut h = host(door(LockState::Locked).with_size(size), size);
    let id = h.accessibility_tree().find_by_name("Unlock").unwrap().id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    pass(&mut h, 3000);
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(h.widget.take_change(), None);
    let offline = GlanceState::Offline("Not connected".into());
    let mut h = host(
        door(LockState::Locked).with_size(size).with_state(offline),
        size,
    );
    let tree = h.accessibility_tree();
    let at = tree.find_by_name("Unlock").unwrap().bounds.center();
    h.dispatch(&down(at));
    pass(&mut h, 1200);
    assert_eq!(h.widget.take_change(), None);
}

const fn seconds(s: u64) -> Duration {
    Duration::from_secs(s)
}
fn song() -> PlayingTrack {
    PlayingTrack::new("Low Tide", "Paper Harbour")
        .with_album("Slow Weather")
        .with_length(seconds(200))
        .with_peaks(peaks(&[0.2, -0.5, 0.9, 0.4], 4))
}

#[test]
fn music_stands_right_in_every_size_and_state() {
    let cover = Arc::new(ImageData::from_solid(8, 4, Color::rgb(200, 40, 40)));
    let long = "A title of many words that no card has room for";
    let make = |track: &PlayingTrack, size, state| {
        let card = NowPlaying::new(track.clone()).with_position(seconds(84));
        card.with_liked(true).with_size(size).with_state(state)
    };
    everywhere(|size, state| make(&song(), size, state));
    for track in [
        song().with_cover(cover),
        PlayingTrack::new(long, long).with_album(long),
        PlayingTrack::default(),
    ] {
        everywhere_moving(true, |size, state| {
            make(&track, size, state).with_playing(true)
        });
    }
}

#[test]
fn a_player_gets_every_wish_once() {
    let size = GlanceSize::Large;
    let card = NowPlaying::new(song()).with_liked(false).with_size(size);
    let mut h = host(card, size);
    for (name, wish) in [
        ("Play", PlayChange::Playing(true)),
        ("Pause", PlayChange::Playing(false)),
        ("Previous", PlayChange::Previous),
        ("Next", PlayChange::Next),
        ("Favorite", PlayChange::Liked(true)),
        ("Favorite", PlayChange::Liked(false)),
    ] {
        h.click_on(name).unwrap();
        assert_eq!(h.widget.take_change(), Some(wish), "{name}");
        assert_eq!(h.widget.take_change(), None);
    }
}

#[test]
fn a_hand_moves_the_music_when_it_lets_go_and_escape_takes_it_back() {
    let size = GlanceSize::Large;
    let card = NowPlaying::new(song()).with_position(seconds(20));
    let mut h = host(card.with_size(size), size);
    let line = h
        .accessibility_tree()
        .find_by_name("Position")
        .unwrap()
        .bounds;
    let at = |part: f32| Point::new(line.x + line.width * part, line.center().y);
    h.dispatch(&down(at(0.1)));
    h.dispatch(&Event::PointerMove(at(0.5)));
    assert_eq!(h.widget.take_change(), None, "before it lets go");
    h.dispatch(&up(at(0.5)));
    let Some(PlayChange::Seek(to)) = h.widget.take_change() else {
        panic!("no place to go on from");
    };
    assert_eq!(to.as_secs_f32().round(), 100.);
    h.dispatch(&down(at(0.9)));
    h.press_key(Key::Escape);
    h.dispatch(&up(at(0.9)));
    assert_eq!(h.widget.take_change(), None);
    assert_eq!(h.widget.position(), to);
    // The line has the keyboard now.
    h.press_key(Key::ArrowLeft);
    let before = to - seconds(5);
    assert_eq!(h.widget.take_change(), Some(PlayChange::Seek(before)));
    h.press_key(Key::End);
    let end = PlayChange::Seek(seconds(200));
    assert_eq!(h.widget.take_change(), Some(end));
}

#[test]
fn seconds_go_by_only_while_it_plays_and_stop_at_the_end() {
    let size = GlanceSize::Medium;
    let card = NowPlaying::new(song()).with_playing(true);
    let mut h = host(card.with_size(size), size);
    pass(&mut h, 2000);
    assert_eq!(h.widget.position().as_secs_f32().round(), 2.);
    h.widget.set_position(seconds(199));
    pass(&mut h, 3000);
    assert_eq!(h.widget.position(), seconds(200));
    h.widget
        .set_track(PlayingTrack::new("Harbour Lights", "Paper Harbour"));
    h.widget.set_playing(false);
    pass(&mut h, 1000);
    assert_eq!(h.widget.position(), Duration::ZERO);
    assert!(!h.is_tick_armed(), "it waits and asks for frames");
    // What is not connected does not play on.
    h.widget.set_playing(true);
    h.widget
        .set_state(GlanceState::Offline("Not connected".into()));
    pass(&mut h, 1000);
    assert_eq!(h.widget.position(), Duration::ZERO);
}

fn devices() -> Vec<DeviceBattery> {
    vec![
        DeviceBattery::new(DeviceShape::Laptop, "Laptop", 9.).with_charging(true),
        DeviceBattery::new(DeviceShape::Tablet, "Tablet", None),
        DeviceBattery::new(DeviceShape::Phone, "Phone", 38.).with_note("Until tonight"),
        DeviceBattery::new(DeviceShape::Watch, "Watch", 12.),
        DeviceBattery::new(DeviceShape::Earbuds, "Earbuds", 3.).with_away("2 h ago"),
    ]
}

#[test]
fn batteries_stand_right_in_every_size_and_state_and_number() {
    let many = [
        DeviceShape::Headphones,
        DeviceShape::Mouse,
        DeviceShape::Keyboard,
        DeviceShape::Speaker,
        DeviceShape::Other,
        DeviceShape::Laptop,
        DeviceShape::Keyboard,
    ];
    let many = many.map(|shape| DeviceBattery::new(shape, "A device with a long name", 50.));
    let one = devices().split_off(3);
    for set in [Vec::new(), one, many.to_vec()] {
        everywhere(|size, state| {
            let card = DeviceBatteries::new(set.clone());
            card.with_size(size).with_state(state)
        });
    }
    everywhere_moving(true, |size, state| {
        let card = DeviceBatteries::new(devices());
        card.with_size(size).with_state(state)
    });
}

#[test]
fn the_light_is_on_the_device_that_needs_charging_first() {
    // Not one that charges already, is away, or has not said how full it is.
    let card = DeviceBatteries::new(devices());
    assert_eq!(card.lowest(), Some(3));
    let charging = devices().into_iter().map(|d| d.with_charging(true));
    assert_eq!(DeviceBatteries::new(charging).lowest(), Some(4));
    assert_eq!(DeviceBatteries::new([]).lowest(), None);
}

#[test]
fn a_device_is_chosen_by_hand_and_arrow_and_not_while_offline() {
    for size in [GlanceSize::Medium, GlanceSize::Large] {
        let mut h = host(DeviceBatteries::new(devices()).with_size(size), size);
        h.click_on("Phone 38%, Until tonight").unwrap();
        assert_eq!(h.widget.take_chosen(), Some(2));
        assert_eq!(h.widget.take_chosen(), None);
        h.press_key(Key::ArrowRight);
        assert_eq!(h.widget.take_chosen(), Some(3), "{size:?}");
        h.widget
            .set_state(GlanceState::Offline("Not connected".into()));
        h.layout();
        h.press_key(Key::ArrowRight);
        assert_eq!(h.widget.take_chosen(), None);
    }
}

#[test]
fn a_screen_reader_hears_every_battery_also_those_without_room() {
    let more = (0..8).map(|i| {
        let level = 90. - f64::from(i);
        DeviceBattery::new(DeviceShape::Other, format!("Lamp {i}"), level)
    });
    for size in SIZES {
        let card = DeviceBatteries::new(more.clone()).with_size(size);
        let mut h = host(card, size);
        let root = h.widget.id();
        let tree = h.accessibility_tree();
        let said = &tree.find(root).unwrap().label;
        assert!(said.starts_with("Lamp 7 83%"), "{said}");
        assert!(said.contains("Lamp 0 90%"), "{said}");
    }
}
