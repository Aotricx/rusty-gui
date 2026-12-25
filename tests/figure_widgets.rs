//! Numbers, dials, the calendar of activity and the frame of light, as a person meets them.
mod kit;
use kit::*;
use rusty_gui::{
    ActivityCalendar, AnimatedNumber, Gauge, GaugeZone, GlowFrame, NumberSize, SimpleDate,
    ZoneTone,
    accessibility::{AccessValue, LivePoliteness},
    locale::{self, Formats},
    prelude::*,
};

fn day(year: i32, month: u8, day: u8) -> SimpleDate {
    match SimpleDate::new(year, month, day) {
        Some(date) => date,
        None => panic!("no such day"),
    }
}

// ------------------------------------------------------------- AnimatedNumber

#[test]
fn a_loss_has_its_minus_before_the_currency() {
    let mut profit = AnimatedNumber::new(12.).with_prefix("$");
    profit.set_value(-1_204.);
    assert_eq!(profit.text(), "\u{2212}$1,204");
}

#[test]
fn a_number_wider_than_its_place_keeps_all_its_digits() {
    let picture = |value| {
        let number = AnimatedNumber::new(value).with_size(NumberSize::Hero);
        still(Column::new().push(number), 200, 120).render().data
    };
    // Only the last digit is another one, and it would be the first to be cut off.
    assert_ne!(picture(81_204_551.), picture(81_204_557.));
}

#[test]
fn the_words_below_a_calendar_count_right() {
    let says = |counts: Vec<u32>| {
        let mut h = still(ActivityCalendar::new(day(2026, 5, 20), counts), 600, 200);
        format!("{:?}", h.layout())
    };
    assert!(says(vec![3]).contains("3 events in 1 day\""));
    assert!(says(vec![0, 0]).contains("No events\""));
    assert!(says(vec![1; 1_200]).contains("1,200 events in 1,200 days"));
}

#[test]
fn a_number_passes_the_probe_in_every_setting() {
    for size in [
        NumberSize::Copy,
        NumberSize::Heading,
        NumberSize::Display,
        NumberSize::Hero,
    ] {
        audit(700, 120, || {
            AnimatedNumber::new(-1_234_567.89)
                .with_decimals(2)
                .with_prefix("€")
                .with_suffix(" net")
                .with_size(size)
        });
    }
}

#[test]
fn a_number_rolls_to_its_new_value_and_then_costs_nothing() {
    let mut h = host(AnimatedNumber::new(199.), 300, 100);
    assert!(!h.is_tick_armed());
    let start = h.render();
    h.widget.set_value(1_200.);
    assert_eq!(
        h.widget.text(),
        "1,200",
        "a reader gets the new value at once"
    );
    wait(&mut h, 60.);
    assert!(h.is_tick_armed());
    let way = h.render();
    evidence(&mut h, "number-rolling");
    wait(&mut h, 2_500.);
    assert!(!h.is_tick_armed());
    let end = h.render();
    assert!(start.data != way.data && way.data != end.data);
    // It ends exactly like a number that was there from the beginning.
    let fresh = host(AnimatedNumber::new(1_200.), 300, 100).render();
    assert!(end.data == fresh.data);
}

#[test]
fn a_number_that_changes_all_the_time_arrives_at_the_last_value() {
    let mut h = host(AnimatedNumber::new(0.), 300, 100);
    for i in 0..200 {
        h.widget.set_value(f64::from(i * 37 % 5_000 - 1_000));
        wait(&mut h, 16.);
    }
    h.widget.set_value(-42.);
    wait(&mut h, 2_500.);
    assert!(!h.is_tick_armed());
    let fresh = host(AnimatedNumber::new(-42.), 300, 100).render();
    assert!(h.render().data == fresh.data);
}

#[test]
fn a_number_without_motion_is_simply_there() {
    let mut h = still(AnimatedNumber::new(1.), 300, 100);
    h.widget.set_value(2.);
    h.layout();
    h.dispatch(&nudge());
    assert!(!h.is_tick_armed());
    let fresh = still(AnimatedNumber::new(2.), 300, 100).render();
    assert!(h.render().data == fresh.data);
}

#[test]
fn a_number_that_is_none_does_no_harm() {
    let mut number = AnimatedNumber::new(f64::NAN).with_decimals(2);
    assert_eq!(number.text(), "0.00");
    number.set_value(f64::INFINITY);
    number.set_value(1e300);
    let mut h = host(number, 900, 100);
    h.render();
    assert!(h.audit().is_empty());
}

// ---------------------------------------------------------------------- Gauge

fn dial() -> Gauge {
    Gauge::new(0., 100., 40.)
        .with_label("Load")
        .with_unit("%")
        .with_goal(60.)
        .with_zones([
            GaugeZone::new(70., "Normal", ZoneTone::Good),
            GaugeZone::new(90., "High", ZoneTone::Warning),
            GaugeZone::new(100., "Full", ZoneTone::Danger),
        ])
}

#[test]
fn a_gauge_passes_the_probe_in_every_setting() {
    for value in [0., 40., 80., 100.] {
        audit(300, 280, || {
            let mut dial = dial();
            dial.set_value(value);
            dial
        });
    }
    audit(140, 140, || Gauge::new(5., 5., 5.));
}

#[test]
fn a_gauge_names_its_zone_and_glides() {
    let mut h = host(dial(), 300, 280);
    let start = h.render();
    h.widget.set_value(250.);
    h.widget.set_value(f64::NAN);
    assert_eq!(h.widget.value(), 100., "the end of the scale");
    let root = h.layout();
    let value = root.semantics.and_then(|s| s.value);
    let Some(AccessValue::Number { now, max, text, .. }) = value else {
        panic!("a number")
    };
    assert_eq!((now, max), (100., 100.));
    assert_eq!(text.as_deref(), Some("100 % Full"));
    h.dispatch(&nudge());
    assert!(h.is_tick_armed());
    wait(&mut h, 600.);
    assert!(!h.is_tick_armed());
    assert!(h.render().data != start.data);
}

// ----------------------------------------------------------- ActivityCalendar

fn year() -> ActivityCalendar {
    ActivityCalendar::new(day(2026, 5, 20), (0..365).map(|i| i % 9)).with_unit("commit", "commits")
}

#[test]
fn a_calendar_passes_the_probe_in_every_setting() {
    audit(900, 240, year);
    audit(390, 280, year);
    audit(390, 280, || ActivityCalendar::new(day(2026, 5, 20), []));
    audit(390, 280, || ActivityCalendar::new(day(2026, 5, 20), [3]));
}

#[test]
fn a_calendar_knows_its_days() {
    let calendar = year();
    assert_eq!(calendar.count_on(day(2026, 5, 20)), Some(364 % 9));
    assert_eq!(calendar.count_on(day(2025, 5, 21)), Some(0));
    assert_eq!(calendar.count_on(day(2025, 5, 20)), None);
    assert_eq!(calendar.count_on(day(2026, 5, 21)), None);
}

#[test]
fn a_calendar_is_read_with_the_arrow_keys() {
    for tag in ["en-US", "de-DE"] {
        let _scope = locale::scoped(Formats::for_tag(tag));
        let mut h = host(year(), 900, 240);
        tab(&mut h);
        h.dispatch(&key(Key::ArrowLeft));
        assert_eq!(h.widget.active_date(), Some(day(2026, 5, 20)));
        h.dispatch(&key(Key::ArrowLeft));
        assert_eq!(h.widget.active_date(), Some(day(2026, 5, 13)), "a week");
        h.dispatch(&key(Key::ArrowDown));
        assert_eq!(h.widget.active_date(), Some(day(2026, 5, 14)), "a day");
        h.dispatch(&key(Key::Enter));
        assert_eq!(h.widget.take_pressed(), Some(day(2026, 5, 14)));
        h.dispatch(&key(Key::Home));
        assert_eq!(h.widget.active_date(), Some(day(2025, 5, 21)));
        h.dispatch(&key(Key::Escape));
        assert_eq!(h.widget.active_date(), None);
    }
}

#[test]
fn a_day_under_the_pointer_is_the_day_that_is_pressed() {
    for (w, compact) in [(900, false), (390, false), (390, true)] {
        let mut h = Host::new(year(), theme(true), w, 280, 2., compact);
        let r = h.layout().bounds;
        let mut seen = Vec::new();
        let mut y = r.y;
        while y < r.bottom() {
            let mut x = r.x;
            while x < r.right() {
                let p = Point::new(x, y);
                h.dispatch(&Event::PointerMove(p));
                let under = h.widget.active_date();
                if let Some(date) = under {
                    if !seen.contains(&date) {
                        h.dispatch(&down(p));
                        h.dispatch(&up(p));
                        assert_eq!(h.widget.take_pressed(), under);
                        seen.push(date);
                    }
                }
                x += 5.;
            }
            y += 5.;
        }
        assert!(seen.len() > 100, "{} days at {w}", seen.len());
        assert!(seen.contains(&day(2026, 5, 20)), "today is always there");
    }
}

// ------------------------------------------------------------------ GlowFrame

#[test]
fn a_glow_frame_passes_the_probe_in_every_setting() {
    for active in [false, true] {
        audit(300, 160, || {
            GlowFrame::new(Button::new("Summarize")).with_active(active)
        });
    }
}

#[test]
fn a_glow_frame_shines_while_there_is_work() {
    let frame = GlowFrame::new(Button::new("Summarize")).with_status("Summarizing");
    let mut h = host(frame, 300, 160);
    assert!(!h.is_tick_armed());
    let quiet = h.render();
    h.widget.set_active(true);
    let root = h.layout();
    let said = find(&root, "Summarizing").and_then(|n| n.semantics.as_ref());
    assert_eq!(said.map(|s| s.live), Some(LivePoliteness::Polite));
    h.widget.set_status("Writing");
    assert!(find(&h.layout(), "Writing").is_some());
    wait(&mut h, 500.);
    let one = h.render();
    wait(&mut h, 300.);
    assert!(one.data != quiet.data && one.data != h.render().data);
    h.widget.set_active(false);
    wait(&mut h, 600.);
    assert!(!h.is_tick_armed(), "it fades out and rests");
    assert!(h.render().data == quiet.data);
}

#[test]
fn a_glow_frame_without_motion_stands_still() {
    let mut h = still(
        GlowFrame::new(Button::new("Go")).with_active(true),
        300,
        160,
    );
    assert!(!h.is_tick_armed());
    let lit = h.render();
    h.widget.set_active(false);
    h.dispatch(&nudge());
    assert!(h.render().data != lit.data);
}

#[test]
fn the_child_of_a_glow_frame_works_as_before() {
    let mut h = host(
        GlowFrame::new(Button::new("Go")).with_active(true),
        300,
        160,
    );
    let p = at(&mut h, "Go").center();
    click(&mut h, p);
    assert!(h.widget.child_mut().was_clicked());
}
