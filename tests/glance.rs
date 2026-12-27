//! The glance cards: the frame they share, and what a person does with each of them.
use rusty_gui::{AccessAction, LivePoliteness, platform::headless::HeadlessHost, prelude::*};

#[path = "../examples/gallery/glance.rs"]
#[allow(dead_code)]
mod glance;
use glance::travel;

fn host<W: Widget>(widget: W, size: Size, theme: Theme, compact: bool) -> HeadlessHost<W> {
    HeadlessHost::new(
        widget,
        theme,
        size.width as u32,
        size.height as u32,
        1.,
        compact,
    )
    .with_padding(Insets::all(0.))
}
fn large<W: Widget>(widget: W) -> HeadlessHost<W> {
    let size = GlanceSize::Large.ideal_size();
    host(widget, size, Theme::default_light(), false)
}
/// Runs until nothing moves, and says how many frames that took.
fn settle<W: Widget>(h: &mut HeadlessHost<W>) -> usize {
    for i in 0..400 {
        if h.step_tick(16.).is_none() {
            return i;
        }
        h.layout();
    }
    panic!("it never comes to rest");
}

#[test]
fn every_card_passes_the_audit_in_every_size_state_and_theme() {
    for (name, make) in glance::samples().iter().chain(travel::MOMENTS) {
        // These samples show a state of their own instead.
        let own_state = matches!(
            *name,
            "missing"
                | "cooling"
                | "light"
                | "car"
                | "oven"
                | "unlocked"
                | "music"
                | "alarm-skipped"
                | "countdown-near"
                | "match-before"
                | "vacuum-docked"
                | "espresso-done"
                | "intervals-rest"
                | "plants-well"
                | "sky-pass"
                | "print-done"
                | "boat-shallow"
        );
        for size in GlanceSize::ALL {
            for state in [
                GlanceState::Live,
                GlanceState::Stale("12 min ago".into()),
                GlanceState::Offline("Not connected".into()),
                GlanceState::Missing("No reading yet".into()),
            ] {
                for theme in [Theme::default_light(), Theme::default_dark()] {
                    for compact in [false, true] {
                        // Also a phone of 320, less its margins.
                        let mut room = size.ideal_size();
                        if compact && size != GlanceSize::Small {
                            room.width = 296.;
                        }
                        let card = make(size, state.clone());
                        let mut h = host(card, room, theme.clone(), compact);
                        let found = h.audit();
                        assert!(found.is_empty(), "{name} {size:?} {state:?}: {found:?}");
                        let words = state.words().filter(|_| !own_state).unwrap_or("");
                        let said = h.accessibility_tree();
                        assert!(
                            said.iter().any(|n| format!("{n:?}").contains(words)),
                            "{name} {size:?} does not say {words:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_rectangle_picks_the_layout_and_a_chosen_size_stays() {
    for size in GlanceSize::ALL {
        let ideal = size.ideal_size();
        let rect = Rect::from_origin_size(Point::ZERO, ideal);
        assert_eq!(GlanceSize::for_rect(rect), size);
    }
    let phone = Rect::new(0., 0., 296., 360.);
    assert_eq!(GlanceSize::for_rect(phone), GlanceSize::Large);
    let theme = Theme::default_light();
    let mut h = large(travel::navigation());
    let ctx = UiContext {
        theme: &theme,
        ..h.context()
    };
    let mut card = GlanceCard::new();
    assert_eq!(card.begin(phone, &ctx), GlanceSize::Large);
    card.set_size(Some(GlanceSize::Small));
    assert_eq!(card.begin(phone, &ctx), GlanceSize::Small);
    h.layout();
}

#[test]
fn parts_move_to_their_new_place_and_stand_still_with_reduced_motion() {
    for reduced in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = reduced;
        let room = GlanceSize::Large.ideal_size();
        let mut h = host(
            travel::navigation().with_size(GlanceSize::Small),
            room,
            theme,
            false,
        );
        h.layout();
        assert!(!h.is_tick_armed());
        h.widget.set_size(Some(GlanceSize::Large));
        h.layout();
        let frames = settle(&mut h);
        assert_eq!(frames == 0, reduced, "{frames} frames");
        assert!(frames < 60, "{frames} frames");
        assert!(!h.is_tick_armed());
    }
}

#[test]
fn the_position_glides_to_each_fix_and_then_rests() {
    let mut h = large(travel::navigation());
    let count = |h: &mut HeadlessHost<Navigation>| {
        let tree = h.accessibility_tree();
        let step = tree.iter().find(|n| n.label.contains("Oak Avenue"));
        step.map(|n| n.label.clone()).unwrap_or_default()
    };
    assert!(count(&mut h).starts_with("120 m, Turn right"));
    h.widget.set_progress(670.);
    h.layout();
    h.step_tick(500.);
    assert!(count(&mut h).starts_with("90 m"), "{}", count(&mut h));
    settle(&mut h);
    assert!(count(&mut h).starts_with("60 m"));
    // Past the turn the next one leads the list, and the old one is gone.
    h.widget.set_progress(760.);
    h.layout();
    settle(&mut h);
    assert_eq!(count(&mut h), "");
    h.widget.set_progress(f32::NAN);
    h.widget.set_progress(1e9);
    h.layout();
    settle(&mut h);
    assert_eq!(h.widget.progress(), h.widget.route_length());
}

#[test]
fn a_step_shows_its_place_and_goes_back_by_mouse_keyboard_and_screen_reader() {
    let mut h = large(travel::navigation());
    let tree = h.accessibility_tree();
    let step = tree.iter().find(|n| n.label.contains("Wren Street"));
    let step = step.expect("the list has the second step").id;
    let press = |h: &mut HeadlessHost<Navigation>| {
        h.perform_accessibility_action(step, &AccessAction::Press);
    };
    press(&mut h);
    assert_eq!(h.widget.take_preview(), Some(Some(3)));
    settle(&mut h);
    press(&mut h);
    assert_eq!(h.widget.take_preview(), Some(None));
    settle(&mut h);
    h.press_key(Key::ArrowDown);
    h.press_key(Key::ArrowDown);
    assert_eq!(h.widget.preview(), Some(3));
    h.press_key(Key::Escape);
    assert_eq!(h.widget.preview(), None);
    let name = h.accessibility_tree();
    let name = name.find(step).expect("still there").label.clone();
    h.click_on(&name).expect("it can be pressed");
    assert_eq!(h.widget.preview(), Some(3));
    // Once the position has passed the place, the map follows the position again.
    h.widget.set_progress(1000.);
    h.layout();
    settle(&mut h);
    assert_eq!(h.widget.preview(), None);
}

#[test]
fn the_compass_turns_the_map_with_the_heading() {
    let mut h = large(travel::navigation().with_progress(800.));
    h.layout();
    h.click_on("Turn the map with the heading")
        .expect("Large has a compass");
    assert!(h.widget.heading_up());
    assert!(settle(&mut h) > 0);
    assert!(!h.is_tick_armed());
}

#[test]
fn the_speed_glides_warns_above_the_limit_and_starts_a_new_trip() {
    let mut h = large(travel::speed());
    h.layout();
    assert!(!h.widget.is_over() && !h.is_tick_armed());
    h.widget.set_speed(58.);
    assert!(h.widget.is_over());
    h.layout();
    assert!(settle(&mut h) > 0);
    h.widget.set_speed(f32::NAN);
    assert_eq!(h.widget.speed(), 0.);
    h.layout();
    h.click_on("New trip").expect("Large has the button");
    assert!(h.widget.take_reset() && !h.widget.take_reset());
    h.press_key(Key::Enter);
    assert!(h.widget.take_reset());
}

#[test]
fn a_flight_glides_tells_a_new_gate_and_keeps_the_bell() {
    let mut h = large(travel::flight());
    h.layout();
    assert!(!h.is_tick_armed());
    h.widget.set_progress(0.8);
    h.widget.set_fact("Gate", "C4");
    h.layout();
    assert!(settle(&mut h) > 0);
    let said = format!("{:?}", h.accessibility_tree());
    assert!(said.contains("Gate C4") && !said.contains("B12"));
    h.widget.set_progress(f32::NAN);
    assert_eq!(h.widget.progress(), 0.);
    h.layout();
    h.click_on("Tell me before landing")
        .expect("Large has the bell");
    assert_eq!(h.widget.take_reminder(), Some(true));
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_reminder(), Some(false));
    assert_eq!(h.widget.take_reminder(), None);
}

#[test]
fn what_comes_drives_to_the_door_says_its_stage_and_has_two_buttons() {
    let mut h = large(travel::parcel());
    h.layout();
    assert!(!h.is_tick_armed());
    h.widget.set_progress(f32::INFINITY);
    assert_eq!(h.widget.progress(), 0.);
    h.widget.set_progress(1e6);
    assert_eq!(h.widget.progress(), h.widget.route_length());
    h.widget.set_stage(9);
    assert_eq!(h.widget.stage(), 2);
    h.layout();
    assert!(settle(&mut h) > 0);
    assert!(format!("{:?}", h.accessibility_tree()).contains("Delivered"));
    h.click_on("Message Robin").expect("Large has the buttons");
    assert_eq!(h.widget.take_action(), Some(0));
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_action(), Some(1));
    assert_eq!(h.widget.take_action(), None);
}

#[test]
fn the_compass_turns_the_short_way_leads_to_a_place_and_holds_a_direction() {
    let mut h = large(travel::compass());
    h.layout();
    assert!(!h.is_tick_armed());
    assert_eq!(h.widget.turn(), Some(54.));
    // From 312 over north to 20 is 68 degrees, so it never shows the south.
    h.widget.set_heading(380.);
    assert_eq!((h.widget.heading(), h.widget.turn()), (20., Some(-14.)));
    h.layout();
    assert!(settle(&mut h) > 0);
    let said = format!("{:?}", h.accessibility_tree());
    assert!(said.contains("20°, North") && said.contains("14° left"));
    h.click_on("Hold this direction")
        .expect("Large has the button");
    assert_eq!(h.widget.held(), Some(20.));
    assert!(h.widget.take_change() && !h.widget.take_change());
    h.widget.set_heading(f32::NAN);
    assert_eq!(h.widget.turn(), Some(20.));
    h.press_key(Key::Enter);
    assert_eq!(h.widget.held(), None);
}

#[test]
fn a_track_grows_while_one_runs_and_shows_the_place_one_looks_at() {
    let hill = |n: usize| (0..=n).map(|i| TrackPoint::new(i as f32 * 10., 0., 100. + i as f32));
    let mut h = large(TrackCard::new(hill(50)));
    h.layout();
    assert!(!h.is_tick_armed());
    let nowhere = TrackPoint::new(f32::NAN, 0., 0.);
    h.widget.set_track(hill(100).chain([nowhere]));
    assert!((h.widget.distance() - 1000.).abs() < 0.1);
    h.layout();
    assert!(settle(&mut h) > 0);
    h.press_key(Key::Tab);
    h.press_key(Key::Home);
    assert_eq!(h.widget.looked_at(), Some((0., 100.)));
    h.press_key(Key::End);
    let (far, height) = h.widget.looked_at().expect("a place");
    assert!((far - 1000.).abs() < 0.1 && (height - 200.).abs() < 0.1);
    assert!(format!("{:?}", h.accessibility_tree()).contains("1.0 km  ·  200 m"));
    h.press_key(Key::Escape);
    assert_eq!(h.widget.looked_at(), None);
    // Without a track there is nothing to look at.
    h.widget.set_track([]);
    h.layout();
    h.press_key(Key::Home);
    assert_eq!(h.widget.looked_at(), None);
    assert!(h.audit().is_empty());
}

#[test]
fn the_weather_goes_through_the_hours_and_comes_back_to_now() {
    let mut h = large(travel::weather(16));
    h.layout();
    assert!(!h.is_tick_armed());
    let hour = |h: &HeadlessHost<WeatherCard>| h.widget.looked_at().map(Forecast::hour);
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    assert_eq!(hour(&h), Some(17));
    h.press_key(Key::End);
    assert_eq!(hour(&h), Some(15));
    assert!(format!("{:?}", h.accessibility_tree()).contains("Partly cloudy"));
    h.press_key(Key::Escape);
    assert_eq!(hour(&h), None);

    // Under the mouse the sun glides, and it goes back when the mouse leaves.
    let mut h = large(travel::weather(16));
    let now = h.render();
    h.dispatch(&Event::PointerMove(Point::new(120., 300.)));
    assert_eq!(hour(&h), Some(0));
    assert!(settle(&mut h) > 0);
    h.dispatch(&Event::PointerMove(Point::new(120., 20.)));
    assert_eq!(hour(&h), None);
    settle(&mut h);
    assert!(h.render().data == now.data);

    // The small size has no hours, so number and sky are those of now.
    let small = |card: WeatherCard| {
        let size = GlanceSize::Small.ideal_size();
        host(card, size, Theme::default_light(), false).render()
    };
    let mut later = travel::weather(16);
    later.look_at(Some(3));
    assert!(small(later).data == small(travel::weather(16)).data);
}

#[test]
fn a_departure_says_when_to_leave_and_goes_to_the_next_one_with_a_reason() {
    let card = |now: f32, walk: f32| {
        DepartureCard::new(
            now,
            walk,
            [
                LineDeparture::new("12", "North Tor", 630).with_last(true),
                LineDeparture::new("7", "Harbor", 610),
            ],
        )
    };
    let line = |h: &HeadlessHost<DepartureCard>| h.widget.chosen().map(|d| d.line().to_owned());
    // What a screen reader hears by itself when it changes.
    let news = |h: &mut HeadlessHost<DepartureCard>| {
        h.layout();
        let tree = h.accessibility_tree();
        let live = tree.iter().find(|n| n.live == LivePoliteness::Polite);
        live.map(|n| n.label.clone()).unwrap_or_default()
    };
    let time = |m: u16| rusty_gui::locale::current().minutes(m);

    let mut h = large(card(600., 6.));
    h.layout();
    assert!(!h.is_tick_armed());
    assert_eq!(
        (line(&h).as_deref(), h.widget.leave_in()),
        (Some("7"), Some(4))
    );
    let before = news(&mut h);
    assert!(before.contains(&format!("Leave by {}", time(604))));
    // The countdown alone is no news.
    h.widget.set_now(601.);
    assert_eq!(news(&mut h), before);

    // A delay arrives while one looks: more time, and it is told.
    let delayed = |minutes, cancelled| {
        [
            LineDeparture::new("7", "Harbor", 610)
                .with_delay(minutes)
                .with_cancelled(cancelled),
            LineDeparture::new("12", "North Tor", 630).with_last(true),
        ]
    };
    h.widget.set_departures(delayed(5, false));
    assert_eq!(h.widget.leave_in(), Some(8));
    assert!(news(&mut h).contains("5 min late"));
    assert!(settle(&mut h) > 0);

    // Another platform is told with its name.
    let [first, second] = delayed(5, false);
    let moved = first.with_platform("Stand D").with_platform_change(true);
    h.widget.set_departures([moved, second]);
    assert!(news(&mut h).contains("Now from Stand D"));

    // Too late on foot, and cancelled: the next one, with the reason.
    h.widget.set_departures(delayed(0, false));
    h.widget.set_now(605.);
    assert_eq!(line(&h).as_deref(), Some("12"));
    let said = news(&mut h);
    assert!(said.contains(&format!("Too late for {}", time(610))));
    assert!(said.contains("Last one today"));
    h.widget.set_now(600.);
    h.widget.set_departures(delayed(0, true));
    assert_eq!(line(&h).as_deref(), Some("12"));
    assert!(news(&mut h).contains(&format!("{} is cancelled", time(610))));

    // After the last one nothing is left.
    h.widget.set_now(640.);
    assert_eq!((line(&h), h.widget.leave_in()), (None, None));
    assert!(news(&mut h).contains("Nothing more today"));
}

#[test]
fn the_tall_button_of_a_phone_leaves_the_words_of_a_departure_free() {
    // The rows of the picture in which the way on foot can be read.
    let rows = |compact: bool, stops: bool| {
        let picture = |walk: &str| {
            let mut to = LineDeparture::new("7", "Harbor", 642).with_platform("Stand B");
            if stops {
                to = to.with_stops(["Mill Lane", "Park", "Oak Avenue"], Some(1.4));
            }
            let words = DepartureWords {
                walk: walk.into(),
                ..DepartureWords::default()
            };
            let next = LineDeparture::new("12", "North Tor", 651);
            let card = DepartureCard::new(624., 6., [to, next]).with_words(words);
            let size = Size::new(328., 360.);
            let card = card.with_size(GlanceSize::Large);
            host(card, size, Theme::default_light(), compact).render()
        };
        let (with, without) = (picture("{n} min to go on foot"), picture(""));
        let long = with.data.len() / 360;
        let pairs = with.data.chunks(long).zip(without.data.chunks(long));
        pairs.filter(|(a, b)| a != b).count()
    };
    for stops in [true, false] {
        assert!(rows(false, stops) > 8);
        assert_eq!(rows(true, stops), rows(false, stops), "with stops: {stops}");
    }
}

#[test]
fn on_my_way_keeps_the_departure_until_it_leaves_or_is_cancelled() {
    let buses = |cancelled| {
        [
            LineDeparture::new("7", "Harbor", 610).with_cancelled(cancelled),
            LineDeparture::new("12", "North Tor", 630),
        ]
    };
    let mut h = large(DepartureCard::new(602., 6., buses(false)));
    h.layout();
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert!(h.widget.is_on_my_way() && h.widget.take_change());
    // Half way there, the walk of six minutes no longer decides.
    h.widget.set_now(607.);
    assert_eq!(h.widget.chosen().map(LineDeparture::line), Some("7"));
    h.widget.set_departures(buses(true));
    assert!(!h.widget.is_on_my_way());
    assert_eq!(h.widget.chosen().map(LineDeparture::line), Some("12"));

    h.widget.set_departures(buses(false));
    h.widget.set_now(602.);
    h.layout();
    assert!(h.click_on("I am on my way").is_ok());
    assert!(h.widget.is_on_my_way());
    h.widget.set_now(611.);
    assert!(!h.widget.is_on_my_way());
    assert_eq!(h.widget.chosen().map(LineDeparture::line), Some("12"));
}

/// One of every card, without a fixed layout: the rectangle it gets picks the size.
fn free_cards() -> Vec<(&'static str, Box<dyn Widget>)> {
    let mut all: Vec<(&'static str, Box<dyn Widget>)> = Vec::new();
    macro_rules! card {
        ($name:literal, $make:expr) => {
            all.push(($name, Box::new($make)));
        };
    }
    let on = |month, day| SimpleDate {
        year: 2027,
        month,
        day,
    };
    let minutes = |m: u64| std::time::Duration::from_secs(m * 60);
    card!("way", travel::navigation());
    card!("speed", travel::speed());
    card!("flight", travel::flight().with_reminder("Tell me", true));
    card!("parcel", travel::parcel());
    card!("compass", travel::compass());
    card!("track", travel::run());
    card!("weather", travel::weather(9));
    card!("departures", travel::departures(3, false));
    let heart = HeartRate::new(72).with_highest(156, 1060).with_resting(54);
    card!(
        "heart",
        heart.with_day([Some((54, 61)), Some((52, 90)), Some((70, 156))], 1)
    );
    let goal = ActivityGoal::new("Move", 412., 520.).with_unit("kcal");
    let day = ActivityDay::new("Mon", "Monday", [Some(540.)]);
    card!("activity", ActivityRings::new([goal]).with_days([day], 0));
    let night = [(SleepStage::Light, 90), (SleepStage::Deep, 200)];
    card!("sleep", SleepNight::new(1392, night));
    let run = WorkoutCard::new("Evening run", 1476);
    let distance = WorkoutMeasure::new("Distance", "5.24", "km");
    let split = WorkoutSplit::new("1", 12., "4:56");
    card!("run", run.with_measures([distance]).with_splits([split]));
    let calm = BreathPattern::new("Calm", [4., 1., 6., 1.]);
    let even = BreathPattern::new("Even", [5., 0., 5., 0.]);
    card!("breathing", BreathingGuide::new([calm, even], 6));
    let water = WaterDay::new(2000.).with_drinks([(440, 300.), (900, 250.)]);
    card!("water", water.with_amounts([200., 300., 500.]));
    let doses = [
        MedicineDose::new(480, "Iron", "1 capsule").with_taken(true),
        MedicineDose::new(780, "Vitamin C", "1 tablet"),
    ];
    card!("medicines", DosesToday::new(doses).with_now(785));
    let heating = Thermostat::new("Living room", 22.5)
        .with_now(21.)
        .with_fan(true);
    let evening = ClimatePeriod::new(1020, 22.5, "Evening");
    card!("heating", heating.with_plan([evening], 1105));
    let lamp = RoomLight::new("Dining table", 75.).with_kelvin(3000., [2200., 6500.]);
    card!("lamp", lamp.with_scenes([LightScene::new("Dinner", 35.)]));
    let sun = EnergyReading::new(1.2)
        .with_solar(4.2)
        .with_battery(46., 1.5);
    let house = HomeEnergy::new("Birch House", sun).with_time(630);
    card!("energy", house.with_day([(0, sun), (300, sun), (630, sun)]));
    let car = CarCharge::new("Family car", 62.).with_plug(CarPlug::Charging);
    card!("car", car.with_limit(80., [50., 100.]));
    let air = AirQuality::new("Bedroom", 32.).with_scale([AirBand::new("Good", 50.)]);
    let air = air.with_parts([AirPart::new("Ozone", "24 ppb", 0.24)]);
    card!(
        "air",
        air.with_advice("Air the room soon").with_purifier(true)
    );
    let washer = HomeAppliance::new(ApplianceKind::Washer, "Washer");
    let washer = washer.with_run(ApplianceRun::Running).with_left(28.);
    card!(
        "washer",
        washer.with_program([("Wash", 40.), ("Spin", 14.)])
    );
    let lock = DoorLock::new("Front door", LockState::Locked).with_since(1362);
    card!("lock", lock.with_log([LockEntry::new(1362, "Ada locked")]));
    let song = PlayingTrack::new("Low Tide", "Paper Harbour").with_length(minutes(4));
    card!("music", NowPlaying::new(song).with_playing(true));
    let laptop = DeviceBattery::new(DeviceShape::Laptop, "Laptop", 64.);
    let watch = DeviceBattery::new(DeviceShape::Watch, "Watch", 12.);
    card!("batteries", DeviceBatteries::new([laptop, watch]));
    let pasta = NamedTimer::new("Pasta", minutes(10)).with_left(minutes(4));
    let dough = NamedTimer::new("Dough", minutes(45)).with_left(minutes(31));
    card!("timers", TimerCard::new([pasta, dough]));
    let alarm = NextAlarm::new(420, minutes(432)).named("Work days");
    card!("alarm", AlarmCard::new(alarm.with_bedtime(1380)));
    card!("world", glance::time::places());
    let review = Meeting::new("a", "Design review", on(3, 8), 625, 685);
    let budget = Meeting::new("b", "Budget", on(3, 8), 795, 840);
    let today = review.into_iter().chain(budget).map(Meeting::online);
    card!("meeting", NextMeeting::new(620, today.collect::<Vec<_>>()));
    let prices = (0..40_u16).map(|i| (540 + i * 5, 84. + f64::from(i % 7)));
    card!(
        "ticker",
        TickerCard::new("Lantern Works", 84.2).with_day(prices)
    );
    let rent = ComingBill::new("Rent", 620., 4);
    card!(
        "budget",
        BudgetCard::new(1180., 12)
            .with_planned(50.)
            .with_bills([rent])
    );
    let island = BigDay::new("Island", on(5, 21)).with_kind(BigDayKind::Holiday);
    let party = BigDay::new("Sam turns 30", on(6, 12));
    card!(
        "days",
        CountdownCard::new(on(4, 8), [island.since(on(2, 1)), party])
    );
    let score = MatchScore::new("2nd half", "Harbor", 2, "Ridge", 1);
    card!("match", ScoreCard::new(score).with_progress(0.7));
    let hall = CleanRoom::new("Hall", Rect::new(0., 0., 5., 4.));
    let bath = CleanRoom::new("Bath", Rect::new(5., 0., 3., 4.));
    let robot = RobotVacuum::new("Robot", [hall, bath]).with_stage(VacuumStage::Cleaning);
    card!(
        "vacuum",
        robot.with_way([Point::new(1., 1.), Point::new(4., 3.)])
    );
    let recipes = [
        ShotRecipe::new("Ristretto", 24.),
        ShotRecipe::new("Espresso", 36.),
    ];
    let shot = EspressoShot::new("Kitchen", recipes).with_stage(EspressoStage::Brewing);
    card!("espresso", shot.with_shot(18., 20.));
    let (hard, rest) = (("Sprint", minutes(1)), ("Rest", minutes(1)));
    card!(
        "intervals",
        IntervalTraining::rounds("Sprints", 8, hard, rest)
    );
    let plants = [
        HousePlant::new("Monstera", PlantKind::Leafy, 54.),
        HousePlant::new("Fern", PlantKind::Fern, 16.),
        HousePlant::new("Daisies", PlantKind::Flower, 61.),
    ];
    card!("plants", PlantCare::new(plants));
    let moon = SkyObject::new(SkyKind::Moon(0.4), "Moon", 800, 1430);
    let planet = SkyObject::new(SkyKind::Ringed, "Saturn", 1000, 200);
    let sky = SkyTonight::new(1060, 400, [moon, planet]);
    card!("sky", sky.with_now(1260).with_clouds(0.5));
    let print = PrintJob::new("Vase", 220).with_stage(PrintStage::Printing);
    card!("print", print.with_layer(140).with_left(48));
    let pads = ["Kick", "Snare", "Clap", "Hat", "Tom"].map(|name| DrumPad::new(name, 1));
    card!("drums", DrumPads::new("Studio", pads));
    let boat = SailingCard::new("Blue Heron", 6.2).with_wind(48., 14.);
    card!("boat", boat.with_heading(215.).with_depth(8., 3.));
    let stops = ["Harbor", "Old Mill", "Fern Bay"].map(RideStop::new);
    card!("train", TrainRide::new("Line 4", stops).with_at(0.4));
    let ridge = MountainHike::new("Ridge", [(0., 1100.), (5., 2100.), (9., 1500.)]);
    card!("hike", ridge.with_walked(3.));
    let candles = [PriceCandle::new(9., 12., 8., 11.); 12];
    let book = OrderBook::new("Copper", candles);
    card!("book", book.with_book([(10.9, 4.)], [(11.1, 6.)]));
    card!("chess", ChessClock::new(["Ada", "Lin"], minutes(10)));
    let tank = Aquarium::new("Tank", [(FishKind::Tetra, 5)]);
    card!("fish", tank.with_temperature(25., [23., 27.]));
    card!(
        "row",
        RowingCard::new().with_goal(2000.).with_distance(700.)
    );
    let launch = ReleaseLaunch::new("Website", ["Build", "Test"]);
    card!("launch", launch.with_steps([StepState::Done; 2]));
    let units = ["web-1", "web-2"].map(|name| RackUnit::new(RackKind::Server, name));
    card!("rack", ServerRack::new("Rack", units));
    all
}
/// A card far from the corner of the window, as large as `size` wants it.
fn far_away(
    card: Box<dyn Widget>,
    size: GlanceSize,
    theme: Theme,
) -> HeadlessHost<Box<dyn Widget>> {
    let mut h = HeadlessHost::new(card, theme, 0, 0, 1., false).with_padding(Insets {
        left: 260.,
        top: 180.,
        right: 30.,
        bottom: 30.,
    });
    resize(&mut h, size);
    h.layout();
    h
}
fn resize(h: &mut HeadlessHost<Box<dyn Widget>>, size: GlanceSize) {
    let ideal = size.ideal_size();
    (h.width, h.height) = (ideal.width as u32 + 290, ideal.height as u32 + 210);
}

#[test]
fn a_card_that_grows_or_shrinks_shows_nothing_beside_its_edge() {
    use GlanceSize::{Large, Medium, Small};
    let theme = Theme::default_dark();
    let mut faults = Vec::new();
    for (from, to) in [(Small, Medium), (Medium, Large), (Large, Small)] {
        for (name, card) in free_cards() {
            let mut h = far_away(card, from, theme.clone());
            resize(&mut h, to);
            h.layout();
            // A third of the way.
            h.step_tick(theme.motion.slow_ms / 3.);
            let done = 1. - (2_f32 / 3.).powi(3);
            let (a, b) = (from.ideal_size(), to.ideal_size());
            let edge = |a: f32, b: f32| a.min(b) + (b - a.min(b)) * done;
            let card = Rect::new(260., 180., edge(a.width, b.width), edge(a.height, b.height));
            let picture = h.render();
            let empty = picture.pixel(2, 2);
            let beside = (0..h.height).flat_map(|y| (0..h.width).map(move |x| (x, y)));
            let found = beside
                .filter(|&(x, y)| !card.inflate(1.).contains(Point::new(x as f32, y as f32)))
                .filter(|&(x, y)| picture.pixel(x, y) != empty)
                .count();
            if found > 0 {
                faults.push(format!("{name} {from:?} to {to:?}: {found} pixels"));
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn a_part_that_only_the_new_size_has_begins_in_its_place() {
    let h = far_away(
        Box::new(travel::weather(9)),
        GlanceSize::Small,
        Theme::default_light(),
    );
    let ctx = h.context();
    let bounds =
        |size: GlanceSize| Rect::from_origin_size(Point::new(260., 180.), size.ideal_size());
    let mut card = GlanceCard::new();
    let small = bounds(GlanceSize::Small);
    card.begin(small, &ctx);
    let title = Rect::new(272., 300., 100., 20.);
    card.part(0, title, &ctx);
    assert!(card.part(1, Rect::ZERO, &ctx).is_empty());
    card.begin(bounds(GlanceSize::Large), &ctx);
    let hours = Rect::new(276., 420., 300., 104.);
    assert_eq!(card.part(1, hours, &ctx), hours);
    // What both have still goes its way.
    assert_eq!(card.part(0, Rect::new(272., 390., 100., 20.), &ctx), title);
    assert_eq!((card.presence(0), card.presence(1)), (1., 0.));
    card.advance(240., &ctx.theme.motion);
    assert_eq!(card.presence(1), 1.);
}

#[test]
fn after_a_change_of_size_a_card_looks_as_if_it_had_always_been_that_large() {
    use GlanceSize::{Large, Small};
    for reduced in [false, true] {
        let mut theme = Theme::default_light();
        theme.motion.reduced = reduced;
        for (from, to) in [(Small, Large), (Large, Small)] {
            let make = || Box::new(travel::weather(9));
            let mut h = far_away(make(), from, theme.clone());
            resize(&mut h, to);
            h.layout();
            if reduced {
                assert!(!h.is_tick_armed(), "it stands still at once");
            }
            settle(&mut h);
            let fresh = far_away(make(), to, theme.clone()).render();
            assert!(
                h.render().data == fresh.data,
                "{from:?} to {to:?}, reduced: {reduced}"
            );
        }
    }
}

#[test]
fn a_growing_card_keeps_its_shadow() {
    let theme = Theme::default_light();
    let mut h = far_away(
        Box::new(travel::weather(9)),
        GlanceSize::Medium,
        theme.clone(),
    );
    resize(&mut h, GlanceSize::Large);
    h.layout();
    h.step_tick(theme.motion.slow_ms / 3.);
    let picture = h.render();
    let bottom = 180. + 170. + 190. * (1. - (2_f32 / 3.).powi(3));
    let below = (0..4).map(|y| picture.pixel(430, bottom.ceil() as u32 + y));
    let empty = picture.pixel(2, 2);
    assert!(
        below.into_iter().any(|p| p != empty),
        "no shadow below {bottom}"
    );
}
