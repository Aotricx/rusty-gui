//! The glance cards about time and money: what a person does with them, and where everything stands.
use rusty_gui::{civil::TimeZone, platform::headless::HeadlessHost, prelude::*};
use std::time::Duration;

const SIZES: [GlanceSize; 3] = GlanceSize::ALL;

/// Lays a card out in every size, theme and way to touch it, and looks for faults. It may move for
/// as long as its reading is live.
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
fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}
/// Lets this much time go by, a tenth of a second at a time.
fn pass<W: Widget>(h: &mut HeadlessHost<W>, seconds: u32) {
    for _ in 0..seconds * 10 {
        h.dispatch(&Event::Tick { dt_ms: 100. });
    }
    h.layout();
}
fn hears<W: Widget>(h: &mut HeadlessHost<W>, words: &str) -> bool {
    let tree = h.accessibility_tree();
    tree.iter().any(|n| n.label.contains(words))
}

fn kitchen() -> TimerCard {
    TimerCard::new([
        NamedTimer::new("Dough", secs(2700)).with_left(secs(1200)),
        NamedTimer::new("Pasta", secs(600)).with_left(secs(12)),
        NamedTimer::new("Tea", secs(240)).finished(secs(130)),
    ])
}

#[test]
fn timers_stand_right_in_every_size_and_state() {
    everywhere_moving(true, |size, state| {
        kitchen().with_size(size).with_state(state)
    });
    // More of them than there is room for, long names, and none at all.
    everywhere_moving(true, |size, state| {
        let many =
            (1..9).map(|i| NamedTimer::new(format!("A long name for number {i}"), secs(5000 * i)));
        TimerCard::new(many).with_size(size).with_state(state)
    });
    everywhere_moving(false, |size, state| {
        TimerCard::new([]).with_size(size).with_state(state)
    });
}

#[test]
fn a_timer_counts_down_ends_and_makes_room_for_the_next() {
    let size = GlanceSize::Large;
    let mut h = host(kitchen().with_size(size), size);
    assert_eq!(h.widget.current(), Some(1));
    pass(&mut h, 5);
    assert_eq!(h.widget.timers()[1].left(), secs(7));
    pass(&mut h, 8);
    assert!(h.widget.timers()[1].is_finished());
    // The one that ends next is on the card. What is over is said, not shown first.
    assert_eq!(h.widget.current(), Some(0));
    assert!(hears(&mut h, "Pasta Done"));
    // Only its age changes from here on, once a minute.
    let mut h = host(
        TimerCard::new([NamedTimer::new("Tea", secs(240)).finished(secs(130))]).with_size(size),
        size,
    );
    assert_eq!(h.widget.tick_interval_ms(), Some(50_000.));
    assert!(hears(&mut h, "Tea Done"));
}

#[test]
fn a_minute_more_goes_to_the_chosen_timer() {
    for size in [GlanceSize::Medium, GlanceSize::Large] {
        let mut h = host(kitchen().with_size(size), size);
        h.click_on("Add a minute, Pasta").unwrap();
        assert_eq!(h.widget.take_change(), Some(TimerChange::Minute(1)));
        assert_eq!(h.widget.timers()[1].left(), secs(72));
        // One that is over burns again, for that minute.
        h.click_on("Tea, Done, 2 min ago").unwrap();
        h.click_on("Add a minute, Tea").unwrap();
        assert_eq!(h.widget.take_change(), Some(TimerChange::Minute(2)));
        assert_eq!(h.widget.timers()[2].left(), secs(60));
        assert!(h.widget.timers()[2].is_running());
    }
}

#[test]
fn the_keyboard_chooses_a_timer_and_lets_it_wait() {
    let size = GlanceSize::Large;
    let mut h = host(kitchen().with_size(size), size);
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowLeft);
    assert_eq!(h.widget.current(), Some(0));
    h.press_key(Key::Tab);
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_change(), Some(TimerChange::Running(0, false)));
    pass(&mut h, 3);
    assert_eq!(h.widget.timers()[0].left(), secs(1200));
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_change(), Some(TimerChange::Running(0, true)));
}

#[test]
fn a_finished_timer_is_cleared_and_an_old_reading_stands_still() {
    let size = GlanceSize::Large;
    let mut h = host(kitchen().with_size(size), size);
    h.click_on("Tea, Done, 2 min ago").unwrap();
    h.click_on("Clear, Tea").unwrap();
    assert_eq!(h.widget.take_change(), Some(TimerChange::Cleared(2)));
    assert_eq!(h.widget.timers().len(), 2);

    let old = GlanceState::Stale("12 min ago".into());
    let mut h = host(kitchen().with_size(size).with_state(old), size);
    pass(&mut h, 3);
    assert_eq!(h.widget.timers()[1].left(), secs(12));
    assert!(!h.is_tick_armed());
}

fn work_day(left: u64) -> NextAlarm {
    NextAlarm::new(420, secs(left))
        .named("Work days")
        .with_bedtime(1380)
        .then("Tue 7:00 AM")
}

#[test]
fn an_alarm_stands_right_in_every_size_state_and_stage() {
    let stages = [
        AlarmStage::Set,
        AlarmStage::Ringing,
        AlarmStage::Snoozed,
        AlarmStage::Skipped,
    ];
    for stage in stages {
        everywhere_moving(true, |size, state| {
            AlarmCard::new(work_day(25_920))
                .with_stage(stage)
                .with_size(size)
                .with_state(state)
        });
    }
    everywhere_moving(false, |size, state| {
        AlarmCard::new(None).with_size(size).with_state(state)
    });
}

#[test]
fn an_alarm_is_left_out_once_and_that_can_be_taken_back() {
    for size in SIZES {
        let mut h = host(AlarmCard::new(work_day(25_920)).with_size(size), size);
        h.click_on("Skip once").unwrap();
        assert_eq!(h.widget.take_change(), Some(AlarmChange::Skip(true)));
        assert!(hears(&mut h, "Skipped"));
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_change(), Some(AlarmChange::Skip(false)));
        assert!(hears(&mut h, "In 7 h 12 min"));
    }
}

#[test]
fn an_alarm_never_rings_by_itself_and_snoozes_when_it_does() {
    let size = GlanceSize::Large;
    let mut h = host(AlarmCard::new(work_day(2)).with_size(size), size);
    pass(&mut h, 3);
    assert_eq!(h.widget.left(), Some(Duration::ZERO));
    assert_eq!(h.widget.stage(), AlarmStage::Set);
    h.widget.set_stage(AlarmStage::Ringing);
    h.layout();
    h.click_on("Snooze").unwrap();
    assert_eq!(h.widget.take_change(), Some(AlarmChange::Snooze));
    h.widget.set_alarm(work_day(540));
    h.layout();
    assert!(hears(&mut h, "Snoozed · In 9 min"));
    h.click_on("Stop").unwrap();
    assert_eq!(h.widget.take_change(), Some(AlarmChange::Stop));
}

#[test]
fn the_sleep_begins_at_bedtime_and_later_only_what_is_left_counts() {
    let size = GlanceSize::Large;
    // In the afternoon, and in the middle of the night.
    for (left, sleep) in [(57_600, "Sleep 8 h"), (10_800, "Sleep 3 h")] {
        let mut h = host(AlarmCard::new(work_day(left)).with_size(size), size);
        assert!(hears(&mut h, sleep), "{sleep}");
    }
}

/// Seven in the evening at home, one in the afternoon there and four in the night there.
fn family() -> WorldHours {
    let at = 1_772_992_800;
    let place = |name: &str, hours: i32| LocalClock::new(name, &TimeZone::fixed(hours * 3600), at);
    WorldHours::new(at, [place("Home", 1), place("Mum", -5), place("Ada", 10)])
}

#[test]
fn places_stand_right_in_every_size_and_state() {
    everywhere_moving(true, |size, state| {
        family().with_size(size).with_state(state)
    });
    everywhere_moving(true, |size, state| {
        let far = |i: i32| {
            let name = format!("The workshop at the end of road {i}");
            LocalClock::new(name, &TimeZone::fixed(i * 9000), 1_772_992_800)
        };
        let mut card = WorldHours::new(1_772_992_800, (-4..5).map(far));
        card.set_shift(-9000);
        card.with_size(size).with_state(state)
    });
    everywhere_moving(false, |size, state| {
        WorldHours::new(0, []).with_size(size).with_state(state)
    });
}

#[test]
fn going_through_the_hours_tells_who_can_talk_and_now_brings_it_back() {
    let size = GlanceSize::Large;
    let mut h = host(family().with_size(size), size);
    assert!(hears(&mut h, "2 of 3 can talk"));
    assert!(hears(&mut h, "Ada 4:00 AM +1 day, Quiet hours"));
    // Tab to the hours, then half an hour with each key.
    h.press_key(Key::Tab);
    for _ in 0..10 {
        h.press_key(Key::ArrowRight);
    }
    assert_eq!(h.widget.shown(), 1_772_992_800 + 5 * 3600);
    // At home the next day has begun too.
    assert!(hears(&mut h, "Ada 9:00 AM, Can talk"));
    assert!(hears(&mut h, "5 h later"));
    h.layout();
    h.click_on("Now").unwrap();
    assert_eq!(h.widget.shown(), 1_772_992_800);
}

#[test]
fn a_moved_clock_still_goes_on() {
    let size = GlanceSize::Small;
    let mut h = host(family().with_size(size), size);
    h.widget.set_shift(3600);
    pass(&mut h, 61);
    assert_eq!(h.widget.shown(), 1_772_992_800 + 3661);
    assert!(hears(&mut h, "Home 8:01 PM"));
}

/// A review with a walk to it, a call at the same time, and one in the afternoon.
fn work() -> Vec<Meeting> {
    let date = SimpleDate {
        year: 2027,
        month: 3,
        day: 8,
    };
    let meeting = |id: &str, from, to| Meeting::new(id, format!("The {id}"), date, from, to);
    let review = meeting("review", 625, 685).unwrap();
    vec![
        meeting("budget", 795, 840).unwrap().online(),
        review.with_location("Harbor House"),
        meeting("standup", 645, 660).unwrap().online(),
        meeting("party", 610, 700)
            .unwrap()
            .with_response(Rsvp::Declined),
    ]
}
fn at(minute: u16) -> NextMeeting {
    NextMeeting::new(minute, work()).with_travel("review", secs(18 * 60))
}

#[test]
fn a_meeting_stands_right_in_every_size_and_state_through_the_day() {
    // Before it, while it runs, shortly before the next one.
    for minute in [590, 650, 790] {
        everywhere_moving(true, |size, state| {
            at(minute).with_size(size).with_state(state)
        });
    }
    everywhere_moving(false, |size, state| {
        at(900).with_size(size).with_state(state)
    });
    // Many at the same time, with long names.
    everywhere_moving(true, |size, state| {
        let many = (0..7).map(|i| {
            let name = format!("Planning of the summer party, group {i}");
            let date = work()[0].date();
            Meeting::new(i.to_string(), name, date, 600 + i * 10, 700).unwrap()
        });
        NextMeeting::new(595, many)
            .with_size(size)
            .with_state(state)
    });
}

/// "Until 11:25" stood on the Join button for a person with large text.
#[test]
fn the_words_of_a_meeting_stand_above_its_button_in_large_text() {
    use rusty_gui::scene::Primitive;
    let date = work()[0].date();
    let review = Meeting::new("review", "Design review", date, 625, 685).unwrap();
    for (scale, online) in [1., 1.25, 1.385, 1.5, 2.]
        .into_iter()
        .flat_map(|scale| [(scale, true), (scale, false)])
    {
        let mut meeting = review.clone();
        if online {
            meeting = meeting.online();
        }
        let card = NextMeeting::new(650, [meeting]).with_size(GlanceSize::Medium);
        let theme = Theme::default_dark().with_text_scale(scale);
        let mut h =
            HeadlessHost::new(card, theme, 340, 160, 1., false).with_padding(Insets::all(0.));
        h.layout();
        pass(&mut h, 1);
        let tree = h.accessibility_tree();
        let button = tree.iter().find(|n| n.label == "Join");
        let end = button.map_or(160. - 16., |n| n.bounds.y);
        assert_eq!(end < 144., online);
        let scene = h.record_scene();
        let runs = scene.commands.iter().filter_map(|c| match &c.primitive {
            Primitive::TextRun(run) => Some(run),
            _ => None,
        });
        for words in ["Now", "Design review", "Until"] {
            let run = runs.clone().find(|run| run.text.starts_with(words));
            let run = run.unwrap_or_else(|| panic!("{scale}: no {words}"));
            assert!(!run.text.contains('…'), "{scale}: {}", run.text);
            let bottom = run.origin.y + run.font_size * 1.2;
            assert!(bottom <= end, "{scale}: {} {bottom} {end}", run.text);
        }
        assert!(h.audit().is_empty(), "{scale}: {:#?}", h.audit());
    }
}

#[test]
fn the_card_says_when_to_leave_and_then_shows_what_comes_next() {
    let size = GlanceSize::Large;
    for (minute, words, id) in [
        (590, "35 min, The review", Some("review")),
        (590, "Leave in 17 min", Some("review")),
        (590, "Also: The standup", Some("review")),
        (608, "Leave now", Some("review")),
        (630, "Now, The review", Some("review")),
        (786, "9 min, The budget", Some("budget")),
        (840, "Nothing more today", None),
    ] {
        let mut h = host(at(minute).with_size(size), size);
        assert!(hears(&mut h, words), "{minute}: {words}");
        assert!(!hears(&mut h, "party"), "a declined one is not shown");
        assert_eq!(h.widget.current(), id, "{minute}");
    }
}

#[test]
fn the_button_opens_the_call_or_shows_the_way() {
    for size in SIZES {
        let mut h = host(at(590).with_size(size), size);
        h.click_on("Show the way").unwrap();
        let way = MeetingAction::Route("review".into());
        assert_eq!(h.widget.take_action(), Some(way));
        h.widget.set_now(790);
        h.layout();
        h.click_on("Join").unwrap();
        let call = MeetingAction::Join("budget".into());
        assert_eq!(h.widget.take_action(), Some(call));
        assert_eq!(h.widget.take_action(), None);
    }
}

#[test]
fn the_minutes_until_a_meeting_run_down_by_themselves() {
    let size = GlanceSize::Small;
    let mut h = host(at(790).with_size(size), size);
    assert!(hears(&mut h, "5 min"));
    pass(&mut h, 61);
    assert!(hears(&mut h, "4 min"));
}

/// A morning that went up, every ten minutes from nine.
fn morning() -> TickerCard {
    let prices = [100., 101., 99., 103., 104.].into_iter().enumerate();
    TickerCard::new("Lantern Works", 100.)
        .with_symbol("LNTN")
        .with_day(prices.map(|(i, price)| (540 + 10 * i as u16, price)))
}

#[test]
fn a_price_stands_right_in_every_size_and_state() {
    everywhere_moving(false, |size, state| {
        let card = morning().with_holding(12.).with_delay("15 min late");
        card.with_size(size).with_state(state)
    });
    // A large sum, a long name, a day that only fell, and one that has not begun.
    everywhere_moving(false, |size, state| {
        TickerCard::new("The Lantern and Harbor Company", 1_250_000.)
            .with_day((540..700).map(|m| (m, 1_250_000. - f64::from(m) * 9.)))
            .with_holding(1500.)
            .with_stage(MarketStage::Closed("Opens Monday at 9:00".into()))
            .with_size(size)
            .with_state(state)
    });
    everywhere_moving(false, |size, state| {
        TickerCard::new("New", 0.).with_size(size).with_state(state)
    });
}

#[test]
fn a_price_that_is_late_or_final_says_so() {
    for size in SIZES {
        let late = morning().with_delay("15 min late");
        let mut h = host(late.with_size(size), size);
        assert!(hears(&mut h, "104.00, +4.0 %"));
        assert!(hears(&mut h, "15 min late"));
        let closed = MarketStage::Closed("Opens Mon 9:00".into());
        h.widget.set_stage(closed);
        assert!(hears(&mut h, "Closed, Opens Mon 9:00"));
    }
    // Without a price there is none, not a zero.
    let size = GlanceSize::Small;
    let mut h = host(TickerCard::new("New", 5.).with_size(size), size);
    assert_eq!(h.widget.price(), None);
    assert!(hears(&mut h, "New, –"));
}

#[test]
fn going_along_the_day_shows_its_prices_and_then_the_newest_again() {
    let size = GlanceSize::Large;
    let mut h = host(morning().with_size(size), size);
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowLeft);
    h.press_key(Key::ArrowLeft);
    assert_eq!(h.widget.looked_at(), Some((560, 99.)));
    assert!(hears(&mut h, "99.00, −1.0 %"));
    // A new price does not take the old one away from under the eyes.
    h.widget.push(590, 105.);
    assert_eq!(h.widget.looked_at(), Some((560, 99.)));
    h.press_key(Key::End);
    assert_eq!(h.widget.looked_at(), None);
    assert!(hears(&mut h, "105.00, +5.0 %"));
    // What came too late or is no number changes nothing.
    h.widget.push(550, 1.);
    h.widget.push(600, f64::NAN);
    assert_eq!(h.widget.price(), Some(105.));
}
/// 300 for ten days, of which 100 are already gone.
fn purse() -> BudgetCard {
    BudgetCard::new(300., 10)
        .with_planned(25.)
        .with_bills([ComingBill::new("Rent", 100., 3)])
}

#[test]
fn money_stands_right_in_every_size_and_state() {
    everywhere_moving(false, |size, state| {
        purse().with_size(size).with_state(state)
    });
    // Much money with many bills, and bills that are higher than what is there.
    for (balance, days) in [(12_480_000., 45), (90., 1), (0., 0)] {
        everywhere_moving(false, |size, state| {
            let bills = (0..6).map(|i| ComingBill::new("A bill with a long name", 40., i * 4));
            BudgetCard::new(balance, days)
                .with_bills(bills)
                .with_size(size)
                .with_state(state)
        });
    }
}

#[test]
fn bills_are_not_free_money_and_a_price_shows_what_it_leaves() {
    let size = GlanceSize::Large;
    let mut h = host(purse().with_size(size), size);
    assert_eq!(h.widget.free(), 200.);
    assert_eq!(h.widget.a_day(), 20.);
    assert!(hears(&mut h, "Rent 100 in 3 days"));
    h.press_key(Key::Tab);
    for _ in 0..5 {
        h.press_key(Key::ArrowRight);
    }
    assert_eq!(h.widget.tried(), 25.);
    assert!(hears(&mut h, "18 a day"));
    // Trying does not spend, and there is no more to try than what is free.
    assert_eq!(h.widget.a_day(), 20.);
    h.press_key(Key::End);
    assert_eq!(h.widget.tried(), 200.);
    h.widget.set_balance(150., 9);
    assert_eq!(h.widget.tried(), 50.);
}

#[test]
fn a_purse_that_is_too_small_for_its_bills_says_so() {
    for size in SIZES {
        let bill = ComingBill::new("Rent", 620., 1);
        let card = BudgetCard::new(500., 5).with_bills([bill]);
        let mut h = host(card.with_size(size), size);
        assert_eq!(h.widget.a_day(), 0.);
        assert!(hears(&mut h, "−120 Bills are higher, 0 a day"));
    }
}
const fn on(month: u8, day: u8) -> SimpleDate {
    SimpleDate {
        year: 2027,
        month,
        day,
    }
}
fn summer() -> CountdownCard {
    let days = [
        BigDay::new("New home", on(9, 1)).with_kind(BigDayKind::Home),
        BigDay::new("Island", on(4, 18))
            .with_kind(BigDayKind::Holiday)
            .since(on(3, 29)),
        BigDay::new("Long ago", on(1, 2)),
    ];
    CountdownCard::new(on(4, 8), days)
}

#[test]
fn a_big_day_stands_right_in_every_size_and_state() {
    // Far away, near, and on the day.
    for (kind, today) in [
        (BigDayKind::Other, on(4, 8)),
        (BigDayKind::Holiday, on(4, 30)),
        (BigDayKind::Party, on(5, 20)),
        (BigDayKind::Home, on(5, 21)),
        (BigDayKind::Goal, on(5, 21)),
    ] {
        everywhere_moving(true, |size, state| {
            let first = BigDay::new("The day with the long name", on(5, 21));
            let more = (6..10).map(|m| BigDay::new("Another one", on(m, 1)));
            let days = [first.with_kind(kind).since(on(1, 1))].into_iter();
            CountdownCard::new(today, days.chain(more))
                .with_size(size)
                .with_state(state)
        });
    }
    everywhere_moving(true, |size, state| {
        CountdownCard::new(on(4, 8), [])
            .with_size(size)
            .with_state(state)
    });
}

#[test]
fn the_next_big_day_comes_first_and_makes_room_when_it_is_over() {
    let size = GlanceSize::Large;
    let mut h = host(summer().with_size(size), size);
    assert_eq!(h.widget.days_left(), Some(10));
    assert!(hears(&mut h, "Island 10 days"));
    assert!(!hears(&mut h, "Long ago"));
    // A person looks at the other one, by hand or with the keys.
    h.click_on("New home, 146 days").unwrap();
    assert_eq!(h.widget.days_left(), Some(146));
    h.click_on("Island, 10 days").unwrap();
    h.widget.set_today(on(4, 18));
    assert_eq!(h.widget.days_left(), Some(0));
    assert!(hears(&mut h, "Island Today"));
    h.widget.set_today(on(4, 19));
    assert_eq!(h.widget.days_left(), Some(135));
    h.widget.set_today(on(9, 2));
    assert_eq!(h.widget.days_left(), None);
}
fn harbor(a: u32, b: u32) -> MatchScore {
    MatchScore::new("2nd half", "Harbor", a, "Ridge", b)
}

#[test]
fn a_match_stands_right_in_every_size_and_state() {
    for phase in [
        MatchPhase::Before(secs(5040)),
        MatchPhase::Before(secs(9 * 86_400)),
        MatchPhase::Live,
        MatchPhase::Break,
        MatchPhase::Finished,
    ] {
        everywhere_moving(true, |size, state| {
            let moments = (0..5).map(|i| {
                let at = i as f32 * 0.2;
                MatchMoment::new(i, at, format!("{i}'"), "A player with a long name")
            });
            ScoreCard::new(harbor(112, 98))
                .with_phase(phase)
                .with_progress(0.7)
                .with_moments(moments)
                .with_size(size)
                .with_state(state)
        });
    }
    // Long names give way, on the board too.
    everywhere_moving(true, |size, state| {
        let score = MatchScore::new("", "Harbor and Lantern United", 0, "The Ridge Walkers", 0);
        ScoreCard::new(score).with_size(size).with_state(state)
    });
}

#[test]
fn a_new_score_turns_the_leaf_and_then_the_board_is_still() {
    let size = GlanceSize::Medium;
    let mut h = host(ScoreCard::new(harbor(2, 1)).with_size(size), size);
    assert!(hears(&mut h, "Harbor 2, Ridge 1, 2nd half, Live"));
    assert!(!h.is_tick_armed());
    h.widget.set_score(harbor(3, 1));
    h.layout();
    assert!(hears(&mut h, "Harbor 3, Ridge 1"));
    assert!(h.widget.wants_tick());
    pass(&mut h, 1);
    assert!(!h.widget.wants_tick());
    h.widget.set_phase(MatchPhase::Finished);
    assert!(!hears(&mut h, "Live"));
}

#[test]
fn before_a_match_the_card_tells_a_time_and_no_score() {
    let before = |left, size| {
        let score = MatchScore::new("Cup final", "Harbor", 0, "Ridge", 0);
        let card = ScoreCard::new(score).with_phase(MatchPhase::Before(secs(left)));
        host(card.with_size(size), size)
    };
    for size in SIZES {
        for (left, words) in [
            (5040, "In 1 h 24 min"),
            (300, "In 5 min"),
            (9 * 86_400 + 7200, "In 9 days"),
        ] {
            let mut h = before(left, size);
            assert!(hears(&mut h, "Harbor – Ridge, "), "{size:?}");
            assert!(hears(&mut h, words), "{size:?} {words}");
            for score in ["Harbor 0", "Ridge 0", "1:24", "1 : 24"] {
                assert!(!hears(&mut h, score), "{size:?} says {score}");
            }
        }
    }
    let mut h = before(5040, GlanceSize::Large);
    pass(&mut h, 61);
    assert!(hears(&mut h, "Cup final · In 1 h 23 min"));
    // The score comes with the match.
    h.widget.set_phase(MatchPhase::Live);
    assert!(hears(&mut h, "Harbor 0, Ridge 0"));
}
