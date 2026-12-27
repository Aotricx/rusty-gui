//! The glance cards that show a whole scene: a train, a mountain, a market, a chess board, an
//! aquarium, a boat race, a rocket and a rack. What a person does with them, and what they say.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};
use std::time::Duration;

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
fn can<W: Widget>(h: &mut Host<W>, name: &str) -> bool {
    let tree = h.accessibility_tree();
    tree.iter().any(|n| n.label == name && !n.states.disabled)
}
fn click<W: Widget>(h: &mut Host<W>, name: &str) {
    h.click_on(name).unwrap();
    h.layout();
}
/// The middle of a control.
fn middle<W: Widget>(h: &mut Host<W>, name: &str) -> Point {
    let tree = h.accessibility_tree();
    let node = tree.iter().find(|n| n.label == name);
    node.unwrap_or_else(|| panic!("no {name}")).bounds.center()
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
fn act<W: Widget>(h: &mut Host<W>, name: &str, action: AccessAction) {
    let tree = h.accessibility_tree();
    let id = tree.iter().find(|n| n.label == name).map(|n| n.id);
    h.perform_accessibility_action(id.unwrap_or_else(|| panic!("no {name}")), &action);
    h.layout();
}
fn s(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn train() -> TrainRide {
    let stops = [
        RideStop::new("Harbor").with_minute(1430),
        RideStop::new("Old Mill").with_minute(1436),
        RideStop::new("Fern Bay")
            .with_minute(4)
            .with_note("Change to line 2"),
        RideStop::new("Clearwater").with_minute(12),
    ];
    TrainRide::new("Line 4", stops).with_at(0.5).with_now(1433)
}
fn hike() -> MountainHike {
    MountainHike::new(
        "Ridge",
        [(0., 1000.), (4., 2000.), (6., 1500.), (8., 1700.)],
    )
    .with_stops([HikeStop::new(HikeKind::Summit, "Eagle peak", 4.)])
    .with_walked(2.)
}
fn market() -> OrderBook {
    let candles = (0..30).map(|i| {
        let open = 100. + f64::from(i % 5);
        PriceCandle::new(open, open + 1., open - 1., open + 0.5)
    });
    OrderBook::new("Copper", candles)
        .with_book([(104.4, 10.), (104., 30.)], [(104.6, 10.), (105., 30.)])
}
fn game() -> ChessClock {
    ChessClock::new(["Ada", "Lin"], s(300)).with_increment(s(3))
}
fn tank() -> Aquarium {
    Aquarium::new("Tank", [(FishKind::Tetra, 6), (FishKind::Angel, 1)])
        .with_temperature(25., [23., 27.])
        .with_values([WaterValue::new("pH", 7., [6.5, 7.5])])
}
fn row() -> RowingCard {
    RowingCard::new()
        .with_goal(2000.)
        .with_distance(500.)
        .with_rate(24.)
        .with_pace(s(120))
}
fn launch(done: usize) -> ReleaseLaunch {
    ReleaseLaunch::new("Website", ["Build", "Test", "Sign"])
        .with_steps((0..done).map(|_| StepState::Done))
}
fn rack() -> ServerRack {
    ServerRack::new(
        "Rack 4",
        [
            RackUnit::new(RackKind::Switch, "Switch").with_load(0.3),
            RackUnit::new(RackKind::Server, "web-1").with_load(0.5),
            RackUnit::new(RackKind::Server, "web-2")
                .with_state(RackState::Down("No answer".into())),
        ],
    )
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
        TrainRide::new("Nothing", []),
        TrainRide::new("One", [RideStop::new("Only")]),
        TrainRide::new("Long", (0..40).map(|i| RideStop::new(format!("Stop {i}")))).with_at(9.5),
        train().with_at(f32::NAN).with_kind(RideKind::Tunnel),
        train().with_at(3.).with_stage(RideStage::Standing),
        train().with_stage(RideStage::Held("Waiting for a green signal".into())),
        MountainHike::new("Nothing", []),
        MountainHike::new("Flat", [(0., 100.), (5., 100.), (f32::NAN, 1.)]).with_walked(f32::NAN),
        hike().with_walked(99.),
        hike().with_warning("A thunderstorm comes up from the west"),
        OrderBook::new("Nothing", []),
        OrderBook::new("No book", [PriceCandle::new(1., 1., 1., 1.)]),
        market().with_closed("Opens Monday at 9:00"),
        market().with_book([], [(105., 3.)]),
        game().with_running(true),
        game().with_left(s(0), s(7000)),
        game().with_position("nonsense", Some("zz")),
        Aquarium::new("Empty", []),
        tank().with_lamp(false),
        tank().with_temperature(31., [23., 27.]),
        RowingCard::new(),
        row()
            .with_paused(true)
            .with_stroke([0., 40., f32::NAN, 10.]),
        row().with_distance(2000.),
        launch(0).with_steps([StepState::Done, StepState::Running]),
        launch(0).with_steps([StepState::Failed]),
        launch(3),
        launch(3).with_stage(LaunchStage::Rising),
        launch(3).with_stage(LaunchStage::Live),
        ReleaseLaunch::new(
            "Many",
            (0..12).map(|i| format!("A step with a long name {i}"))
        ),
        ServerRack::new("Empty", []),
        rack(),
        ServerRack::new(
            "Full",
            (0..24).map(|i| RackUnit::new(RackKind::Storage, format!("files-{i}")).with_load(1.))
        ),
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
    let old = || GlanceState::Stale("Old".into());
    let cards: [(&str, bool, Box<dyn Widget>); 16] = [
        ("rides", true, Box::new(train())),
        (
            "stands",
            false,
            Box::new(train().with_stage(RideStage::Standing)),
        ),
        ("old ride", false, Box::new(train().with_state(old()))),
        ("walks", true, Box::new(hike())),
        ("sits", false, Box::new(hike().with_walking(false))),
        ("market", false, Box::new(market())),
        ("clock stands", false, Box::new(game())),
        ("clock runs", true, Box::new(game().with_running(true))),
        ("fish swim", true, Box::new(tank())),
        ("fish sleep", false, Box::new(tank().with_lamp(false))),
        ("rows", true, Box::new(row())),
        ("rests", false, Box::new(row().with_paused(true))),
        ("waits", false, Box::new(launch(1))),
        (
            "is live",
            false,
            Box::new(launch(3).with_stage(LaunchStage::Live)),
        ),
        ("lamps", true, Box::new(rack())),
        ("old rack", false, Box::new(rack().with_state(old()))),
    ];
    for (name, lives, card) in cards {
        assert_eq!(large(card).is_tick_armed(), lives, "{name}");
    }
    let calm: [Box<dyn Widget>; 6] = [
        Box::new(train()),
        Box::new(hike()),
        Box::new(tank()),
        Box::new(row()),
        Box::new(launch(3).with_stage(LaunchStage::Rising)),
        Box::new(rack()),
    ];
    for (i, card) in calm.into_iter().enumerate() {
        assert!(
            !still(card).is_tick_armed(),
            "{i} moves without being asked"
        );
    }
}

#[test]
fn a_ride_past_midnight_says_how_long_it_is_and_rings_once_before_the_stop() {
    let mut h = large(train().with_bell(true));
    assert_eq!(h.widget.stops_left(), 3);
    assert!(hears(&mut h, "19 min"));
    // To the stop before the last, with the keyboard and with a screen reader.
    act(&mut h, "Where to get off", AccessAction::Decrement);
    assert_eq!(h.widget.take_exit(), Some(2));
    assert!(hears(&mut h, "11 min"));
    assert!(!h.widget.take_wake());
    h.widget.set_at(1.);
    assert!(h.widget.take_wake() && !h.widget.take_wake());
    h.widget.set_at(1.5);
    assert!(!h.widget.take_wake(), "it does not ring at every report");
    // Nobody gets off where the train has been.
    act(&mut h, "Where to get off", AccessAction::SetValueNumber(0.));
    assert_eq!(h.widget.exit(), 2);
    h.widget.set_at(2.);
    h.widget.set_stage(RideStage::Standing);
    assert!(hears(&mut h, "Get off: Fern Bay"));
}

#[test]
fn a_person_looks_ahead_along_the_ridge_and_comes_back() {
    let name = "Look along the way";
    let mut h = large(hike());
    let left = h.widget.time_left();
    assert_eq!(h.widget.climb_left().round(), 700.);
    let from = middle(&mut h, name);
    h.dispatch(&down(from));
    for i in 0..12 {
        h.dispatch(&Event::PointerMove(Point::new(
            from.x + 6. * i as f32,
            from.y,
        )));
    }
    let at = h.widget.looked_at().expect("the thumb was taken");
    assert!(at > 2.5, "{at}");
    h.dispatch(&up(Point::new(from.x + 66., from.y)));
    h.layout();
    assert_eq!(h.widget.looked_at(), Some(at), "it stays to be read");
    act(&mut h, name, AccessAction::SetValueNumber(4.));
    assert!(hears(&mut h, "Eagle peak, 4.0 km, 2000 m") || h.widget.looked_at() == Some(4.));
    click(&mut h, "Back");
    assert_eq!(h.widget.looked_at(), None);
    // A finger on the picture somewhere else moves the page.
    let beside = Point::new(from.x, from.y + 60.);
    let touch = Event::Touch {
        id: 1,
        phase: TouchPhase::Started,
        pos: beside,
    };
    assert!(!h.dispatch(&touch).handled);
    h.widget.set_walked(5.);
    assert!(h.widget.time_left() < left);
    h.widget.set_walked(8.);
    assert_eq!(h.widget.time_left(), s(0));
    assert!(hears(&mut h, "You are there"));
}

#[test]
fn the_book_says_what_an_order_costs_and_never_trades() {
    let name = "Size of an order";
    let mut h = large(market());
    let quote = h.widget.quote(-20.);
    assert_eq!((quote.size, quote.worst), (20., 104.));
    assert!((quote.average - 104.2).abs() < 1e-9);
    assert_eq!(h.widget.quote(1e9).size, 40.);
    act(&mut h, name, AccessAction::SetValueNumber(100.));
    assert_eq!(h.widget.looked_at(), 40.);
    act(&mut h, name, AccessAction::SetValueNumber(-100.));
    assert_eq!(h.widget.looked_at(), -40.);
    click(&mut h, "Clear");
    assert_eq!(h.widget.looked_at(), 0.);
    h.widget.set_price(f64::NAN);
    assert_eq!(h.widget.price(), 104.5);
    h.widget.set_closed("Opens Monday");
    h.layout();
    assert!(!can(&mut h, name));
    assert!(hears(&mut h, "Opens Monday"));
}

#[test]
fn the_chess_clock_counts_also_without_motion_until_the_time_is_up() {
    for reduced in [false, true] {
        let card = game().with_left(s(12), s(300));
        let mut h = if reduced { still(card) } else { large(card) };
        click(&mut h, "Go on");
        assert_eq!(h.widget.take_event(), Some(ChessEvent::Resumed));
        pass(&mut h, 2.);
        assert!((h.widget.left(ChessSide::White).as_secs_f32() - 10.).abs() < 0.2);
        // Only the one who has to move can press.
        assert!(!can(&mut h, "Lin ends the move"));
        click(&mut h, "Ada ends the move");
        assert_eq!(
            h.widget.take_event(),
            Some(ChessEvent::Pressed(ChessSide::White))
        );
        assert_eq!(h.widget.left(ChessSide::White).as_secs(), 13);
        pass(&mut h, 1.);
        click(&mut h, "Lin ends the move");
        pass(&mut h, 14.);
        assert!(h.widget.left(ChessSide::White).is_zero());
        assert_eq!(
            h.widget.take_event(),
            Some(ChessEvent::Pressed(ChessSide::Black))
        );
        assert_eq!(
            h.widget.take_event(),
            Some(ChessEvent::TimeUp(ChessSide::White))
        );
        assert!(!h.widget.is_running() && !h.is_tick_armed());
        assert!(hears(&mut h, "Ada Time is up"));
    }
}

#[test]
fn the_board_shows_the_position_it_was_given_and_keeps_it_when_the_text_is_wrong() {
    let mut h = large(game());
    let start = h.render();
    h.widget.set_position("8/8/8/8/8/8/8/4K2k b", Some("d1e1"));
    pass(&mut h, 2.);
    assert_eq!(h.widget.turn(), ChessSide::Black);
    assert!(hears(&mut h, "d1–e1"));
    let end = h.render();
    assert_ne!(start.data, end.data);
    for wrong in ["", "9/8/8/8/8/8/8/8 w", "8/8/8 w", "8/8/8/8/8/8/8/7x w"] {
        h.widget.set_position(wrong, None);
        pass(&mut h, 1.);
        assert_eq!(h.render().data, end.data, "{wrong:?}");
    }
}

#[test]
fn the_fish_are_fed_once_and_the_lamp_goes_out() {
    let mut h = large(tank());
    click(&mut h, "Feed the fish");
    assert!(h.widget.take_feed() && !h.widget.take_feed());
    assert!(!can(&mut h, "Feed the fish"), "not twice while they eat");
    pass(&mut h, 10.);
    assert!(can(&mut h, "Feed the fish"));
    click(&mut h, "Lamp");
    assert_eq!(h.widget.take_lamp(), Some(false));
    pass(&mut h, 1.);
    assert!(!h.is_tick_armed(), "at night the fish rest");
    h.widget
        .set_values([WaterValue::new("pH", 8.1, [6.5, 7.5])]);
    assert!(!h.widget.is_well());
    assert!(hears(&mut h, "pH is too high"));
    // Without motion the food does not stay forever either.
    let mut h = still(tank());
    click(&mut h, "Feed the fish");
    pass(&mut h, 10.);
    assert!(can(&mut h, "Feed the fish"));
}

#[test]
fn the_rower_rests_with_the_person() {
    let mut h = large(row());
    click(&mut h, "Pause");
    assert_eq!(h.widget.take_paused(), Some(true));
    pass(&mut h, 1.);
    assert!(!h.is_tick_armed());
    click(&mut h, "Go on");
    assert_eq!(h.widget.take_paused(), Some(false));
    assert!(h.is_tick_armed());
    h.widget.set_distance(2100.);
    assert_eq!(h.widget.done(), Some(1.));
    assert!(hears(&mut h, "Goal reached"));
}

#[test]
fn a_release_leaves_only_when_the_lever_is_pulled_to_its_end() {
    let mut h = large(launch(2));
    assert!(!can(&mut h, "Launch"), "a step is missing");
    h.widget.set_step(2, StepState::Done);
    h.layout();
    let from = middle(&mut h, "Launch");
    h.dispatch(&down(from));
    h.dispatch(&Event::PointerMove(Point::new(from.x + 20., from.y - 14.)));
    h.dispatch(&up(Point::new(from.x + 20., from.y - 14.)));
    pass(&mut h, 1.);
    assert!(h.widget.is_ready() && !h.widget.take_launch());
    assert_eq!(middle(&mut h, "Launch"), from, "it springs back");
    h.dispatch(&down(from));
    h.dispatch(&Event::PointerMove(Point::new(from.x + 200., from.y)));
    assert_eq!(h.widget.stage(), LaunchStage::Rising);
    assert!(h.widget.take_launch() && !h.widget.take_launch());
    pass(&mut h, 20.);
    h.widget.set_stage(LaunchStage::Live);
    pass(&mut h, 10.);
    assert!(!h.is_tick_armed(), "in orbit nothing moves");
}

#[test]
fn a_held_key_and_a_screen_reader_launch_too() {
    for reduced in [false, true] {
        let mut h = if reduced {
            still(launch(3))
        } else {
            large(launch(3))
        };
        h.press_key(Key::Tab);
        h.press_key(Key::Enter);
        pass(&mut h, 0.3);
        assert!(h.widget.is_ready());
        let up = |key| Event::KeyUp {
            key,
            modifiers: Modifiers::default(),
        };
        h.dispatch(&up(Key::Enter));
        pass(&mut h, 1.);
        assert!(h.widget.is_ready(), "it was let go too early");
        h.press_key(Key::Character(' '));
        pass(&mut h, 1.);
        assert!(h.widget.take_launch(), "reduced motion: {reduced}");
    }
    let mut h = large(launch(3));
    act(&mut h, "Launch", AccessAction::Press);
    assert!(h.widget.take_launch());
    let mut h = large(launch(0).with_steps([StepState::Done, StepState::Failed]));
    assert!(hears(&mut h, "Test failed"));
    click(&mut h, "Try again");
    assert_eq!(h.widget.take_again(), Some(1));
}

#[test]
fn the_rack_shows_the_machine_in_trouble_until_a_person_goes_to_another() {
    let mut h = large(rack());
    assert_eq!((h.widget.running(), h.widget.shown()), (2, 2));
    assert!(hears(&mut h, "web-2: No answer"));
    assert!(!can(&mut h, "The one below"));
    click(&mut h, "The one above");
    assert_eq!(h.widget.shown(), 1);
    assert!(hears(&mut h, "web-1 Running"));
    h.widget.set_shown(None);
    assert_eq!(h.widget.shown(), 2);
    h.widget
        .set_units([RackUnit::new(RackKind::Server, "web-1")]);
    h.layout();
    assert_eq!(h.widget.shown(), 0);
    assert!(hears(&mut h, "All running"));
}

/// A long page on a phone with one control in it, and how far it is scrolled.
fn page<W: Widget + 'static>(card: W) -> Host<Scrollable<Column>> {
    let rows = (0..30).map(|i| Text::new(format!("Line {i}")));
    let column = rows.fold(Column::new().push(card), Column::push);
    let theme = Theme::default_dark();
    let mut h = HeadlessHost::new(Scrollable::new(column), theme, 340, 560, 1., true)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
/// A finger that comes down, goes through the points and lifts at the last one.
fn finger<W: Widget>(h: &mut Host<W>, way: &[Point]) {
    let touch = |phase, pos| Event::Touch { id: 1, phase, pos };
    h.dispatch(&touch(TouchPhase::Started, way[0]));
    pass(h, 0.1);
    for pos in way {
        h.dispatch(&touch(TouchPhase::Moved, *pos));
        pass(h, 0.04);
    }
    h.dispatch(&touch(TouchPhase::Ended, way[way.len() - 1]));
    pass(h, 0.1);
}

#[test]
fn the_first_touch_pulls_the_lever_inside_a_page_that_scrolls() {
    let to = |p: Point, x: f32, y: f32| Point::new(p.x + x, p.y + y);
    let top = |h: &mut Host<_>| {
        let tree = h.accessibility_tree();
        let line = tree.iter().find(|n| n.label == "Line 1");
        line.map(|n| n.bounds.y)
    };
    let mut h = page(launch(3).with_size(GlanceSize::Large));
    let (at, before) = (middle(&mut h, "Launch"), top(&mut h));
    // Beside the lever the finger scrolls, and back.
    let beside = to(at, -90., 0.);
    finger(
        &mut h,
        &[beside, to(beside, 0., -40.), to(beside, 0., -90.)],
    );
    assert_ne!(top(&mut h), before);

    let mut h = page(launch(3).with_size(GlanceSize::Large));
    finger(
        &mut h,
        &[at, to(at, 45., -30.), to(at, 90., -10.), to(at, 200., 0.)],
    );
    pass(&mut h, 0.5);
    assert_eq!(top(&mut h), before);
    assert!(hears(&mut h, "On its way"));
}
