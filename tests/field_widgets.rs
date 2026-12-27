//! Fields for tags, codes, stars, ranges, dates and commands, as a person meets them.
mod kit;
use kit::*;
use rusty_gui::{
    AccessAction, CodeInput, CommandDial, DateRange, DateRangePicker, DialItem, NumberField,
    PathSlider, PullLever, RangeSlider, SimpleDate, StarRating, TagInput,
    clipboard::{Clipboard, MemoryClipboard},
    locale::{self, Formats},
    prelude::*,
};

fn say<T: Widget>(h: &mut Host<T>, text: &str) {
    h.dispatch(&Event::TextInput(text.into()));
    h.layout();
}
fn press<T: Widget>(h: &mut Host<T>, k: Key) {
    h.dispatch(&key(k));
    h.layout();
}
fn day(month: u8, day: u8) -> SimpleDate {
    SimpleDate {
        year: 2026,
        month,
        day,
    }
}

// ------------------------------------------------------------------- TagInput

fn people() -> TagInput {
    TagInput::new(["ada@example.com", "linus"])
        .with_label("Invite")
        .with_placeholder("Add an address")
        .with_suggestions(["grace@example.com"])
        .with_check(|t| t.contains('@'))
}
fn tags(h: &Host<TagInput>) -> Vec<String> {
    h.widget.tags().map(String::from).collect()
}

#[test]
fn tags_pass_the_probe_in_every_setting() {
    audit(420, 300, people);
    audit(200, 500, || {
        TagInput::new([
            "one",
            "a tag that is longer than the whole field is wide",
            "x",
        ])
    });
    audit(300, 100, || {
        TagInput::new([""; 0]).with_placeholder("Topics")
    });
}

#[test]
fn tags_come_from_typing_pasting_and_the_offer() {
    let mut h = host(TagInput::new([""; 0]).with_suggestions(["Grace"]), 400, 200);
    tab(&mut h);
    say(&mut h, "red");
    press(&mut h, Key::Enter);
    assert_eq!(tags(&h), ["red"]);
    assert_eq!(h.widget.draft(), "");
    say(&mut h, "green, blue;Red");
    press(&mut h, Key::Enter);
    assert_eq!(tags(&h), ["red", "green", "blue"], "no tag twice");
    say(&mut h, "gr");
    evidence(&mut h, "tags-offer");
    press(&mut h, Key::Tab);
    assert_eq!(tags(&h), ["red", "green", "blue", "Grace"]);
    assert!(h.widget.take_changed());
    assert!(!h.widget.take_changed());
}

#[test]
fn tags_that_nearly_fill_a_line_leave_no_empty_line_below() {
    let make = |wide| {
        let field = TagInput::new(["ada@example.com"]).with_label("People");
        host(Column::new().push(field), wide, 200)
    };
    let mut h = make(400);
    let (row, tag) = (at(&mut h, "People"), at(&mut h, "Remove ada@example.com"));
    // Behind the tag there is room for a cursor, but not for a word.
    let mut tight = make((row.x + tag.right()) as u32 + 40);
    let now = at(&mut tight, "People");
    assert_eq!(now.height, row.height);
}

#[test]
fn checks_and_formats_may_bring_what_they_need() {
    let (home, sign) = (String::from("@example.com"), String::from("€"));
    let mut people = TagInput::new(["ada@example.com"]).with_check(move |t| t.ends_with(&home));
    assert!(people.is_valid());
    people.add("eve@elsewhere.com");
    assert!(!people.is_valid());
    people.clear();
    assert!(people.is_valid() && people.tags().count() == 0);
    let price = RangeSlider::new(0., 100., 10., 40.).with_format(move |v| format!("{v} {sign}"));
    let tree = host(price.with_label("Price"), 300, 120).layout();
    assert!(format!("{tree:?}").contains("40 €"));
}

#[test]
fn a_pasted_column_becomes_one_tag_for_every_line() {
    let mut column = MemoryClipboard::new();
    assert!(
        column
            .write_text("ada@example.com\r\ngrace@example.com\r\n")
            .is_ok()
    );
    let mut h = host(TagInput::new([""; 0]).with_clipboard(column), 400, 200);
    tab(&mut h);
    let command = Modifiers {
        ctrl: true,
        meta: true,
        ..Modifiers::default()
    };
    h.dispatch(&chord(Key::Character('v'), command));
    press(&mut h, Key::Enter);
    assert_eq!(tags(&h), ["ada@example.com", "grace@example.com"]);
}

#[test]
fn tags_go_by_backspace_by_the_cross_and_by_a_reader() {
    let mut h = host(TagInput::new(["a", "b", "c", "d"]), 400, 200);
    tab(&mut h);
    press(&mut h, Key::Backspace);
    assert_eq!(
        tags(&h).len(),
        4,
        "the first press only shows what would go"
    );
    press(&mut h, Key::Backspace);
    assert_eq!(tags(&h), ["a", "b", "c"]);
    let b = at(&mut h, "Remove b");
    click(&mut h, Point::new(b.right() - b.height * 0.5, b.center().y));
    assert_eq!(tags(&h), ["a", "c"]);
    let root = h.layout();
    let Some(a) = find(&root, "Remove a").map(|n| n.id) else {
        panic!("no tag")
    };
    h.perform_accessibility_action(a, &rusty_gui::AccessAction::Press);
    assert_eq!(tags(&h), ["c"]);
}

#[test]
fn a_full_list_of_tags_keeps_the_text_that_has_no_room() {
    let mut h = host(TagInput::new(["a"]).with_limit(2), 400, 200);
    tab(&mut h);
    say(&mut h, "b,c");
    press(&mut h, Key::Enter);
    assert_eq!(tags(&h), ["a", "b"]);
    say(&mut h, "later");
    press(&mut h, Key::Enter);
    assert!(h.widget.draft().contains("later"));
    assert_eq!(tags(&h).len(), 2);
}

#[test]
fn a_tag_that_fails_the_check_is_said_to_be_wrong() {
    let mut h = host(people(), 420, 200);
    assert!(!h.widget.is_valid());
    let root = h.layout();
    assert!(find(&root, "Remove linus, not valid").is_some());
    h.widget.remove(1);
    assert!(h.widget.is_valid());
}

// ------------------------------------------------------------------ CodeInput

#[test]
fn a_code_passes_the_probe_in_every_setting() {
    for groups in [0, 3] {
        audit(390, 200, || {
            let mut code = CodeInput::new(6).with_groups_of(groups);
            code.set_code("12");
            code.set_error("Wrong code");
            code
        });
    }
    audit(280, 200, || CodeInput::new(8).with_letters(true));
}

#[test]
fn a_code_completes_once_by_typing_or_by_pasting() {
    let mut h = host(CodeInput::new(6).with_groups_of(3), 420, 160);
    tab(&mut h);
    for d in ["1", "2", "x", "3", "4", "5"] {
        say(&mut h, d);
    }
    assert_eq!(h.widget.code(), "12345", "a letter is no digit");
    assert_eq!(h.widget.take_completed(), None);
    say(&mut h, "6");
    assert_eq!(h.widget.take_completed().as_deref(), Some("123456"));
    assert_eq!(h.widget.take_completed(), None);
    h.widget.set_error("Wrong code");
    evidence(&mut h, "code-error");
    // The next digit begins again.
    h.widget.clear();
    say(&mut h, "654 321");
    assert_eq!(h.widget.take_completed().as_deref(), Some("654321"));
}

#[test]
fn a_code_can_be_corrected() {
    let mut h = host(CodeInput::new(4), 420, 160);
    tab(&mut h);
    say(&mut h, "123");
    press(&mut h, Key::Backspace);
    assert_eq!(h.widget.code(), "12");
    say(&mut h, "99");
    assert_eq!(h.widget.take_completed().as_deref(), Some("1299"));
}

#[test]
fn an_error_longer_than_its_boxes_is_written_out() {
    let mut code = CodeInput::new(4);
    let error = "This is not the right code. Try it again.";
    code.set_error(error);
    let mut h = still(Column::new().push(code), 400, 200);
    let place = at(&mut h, error);
    assert!(place.height > 34., "{place:?}");
    evidence(&mut h, "code-long-error");
}

#[test]
fn a_hidden_code_is_not_told() {
    let mut h = host(CodeInput::new(4).with_masked(true), 420, 160);
    h.widget.set_code("4321");
    let said = format!("{:?}", h.layout());
    assert!(!said.contains("4321"));
}

// ----------------------------------------------------------------- StarRating

#[test]
fn stars_pass_the_probe_in_every_setting() {
    audit(360, 120, || StarRating::new(3.5).with_halves(true));
    audit(360, 120, || {
        StarRating::new(4.3)
            .with_read_only(true)
            .with_note("4.3 of 5")
    });
    audit(560, 120, || StarRating::new(4.).with_max(10));
}

#[test]
fn stars_follow_the_pointer_and_the_keys() {
    let mut h = host(StarRating::new(0.).with_halves(true), 360, 120);
    let empty = h.render();
    let r = at(&mut h, "Rating");
    h.dispatch(&Event::PointerMove(Point::new(r.x + 60., r.center().y)));
    assert!(
        h.render().data != empty.data,
        "shows what a press would give"
    );
    assert_eq!(h.widget.value(), 0.);
    click(&mut h, Point::new(r.x + 60., r.center().y));
    let given = h.widget.take_changed();
    assert_eq!(given, Some(h.widget.value()));
    assert_eq!(given, Some(2.5));
    h.widget.set_value(3.);
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.widget.value(), 3.5);
    press(&mut h, Key::End);
    assert_eq!(h.widget.value(), 5.);
    press(&mut h, Key::Character('2'));
    assert_eq!(h.widget.value(), 2.);
}

#[test]
fn stars_of_others_cannot_be_changed() {
    let mut h = host(StarRating::new(4.3).with_read_only(true), 360, 120);
    assert_eq!(h.widget.value(), 4.3);
    let r = h.layout().bounds;
    click(&mut h, Point::new(r.x + 40., r.y + 40.));
    assert_eq!(h.widget.value(), 4.3);
    assert_eq!(h.widget.take_changed(), None);
}

// ---------------------------------------------------------------- NumberField

fn days() -> NumberField {
    NumberField::new(1., 31., 5.)
        .with_unit("days")
        .with_label("Every")
}

#[test]
fn a_number_passes_the_probe_in_every_setting() {
    audit(200, 120, days);
    audit(360, 120, || {
        NumberField::new(0., 9_999_999., 1_234_567.).with_decimals(2)
    });
    audit(200, 120, || {
        NumberField::new(1., 9., 1.).with_unit("kilometers an hour")
    });
    audit(200, 120, || days().with_disabled(true));
}

#[test]
fn a_number_is_typed_and_never_leaves_its_limits() {
    let mut h = host(days(), 240, 80);
    tab(&mut h);
    let write = |h: &mut Host<NumberField>, text: &str| {
        h.press_keys("secondary-a").unwrap();
        say(h, text);
    };
    write(&mut h, "12");
    assert_eq!(h.widget.take_changed(), Some(12.));
    // On the way to a number nothing is lost, and what is none brings back the last one.
    for (typed, value) in [("", 12.), ("many", 12.), ("400", 31.), ("0", 1.)] {
        write(&mut h, typed);
        assert!((1. ..=31.).contains(&h.widget.value()), "{typed:?}");
        press(&mut h, Key::Enter);
        assert_eq!(h.widget.value(), value, "{typed:?}");
        assert!(h.widget.was_submitted());
    }
    // Leaving the field does the same as Enter.
    write(&mut h, "99");
    h.dispatch(&Event::FocusLost);
    assert_eq!(h.widget.value(), 31.);
}

#[test]
fn a_number_goes_up_and_down_with_keys_buttons_and_a_held_button() {
    let weight = NumberField::new(0., 10., 2.25).with_step(0.5);
    assert_eq!(weight.value(), 2.3, "as many decimals as the step");
    let mut h = host(weight, 240, 80);
    tab(&mut h);
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.widget.value(), 2.5, "the next step from between two");
    press(&mut h, Key::PageUp);
    assert_eq!(h.widget.value(), 7.5);
    press(&mut h, Key::ArrowDown);
    assert_eq!(h.widget.take_changed(), Some(7.));
    h.click_on("Decrease").unwrap();
    assert_eq!(h.widget.value(), 6.5);
    let more = at(&mut h, "Increase").center();
    h.dispatch(&down(more));
    assert_eq!(h.widget.value(), 6.5, "a finger may only want to scroll");
    wait(&mut h, 600.);
    let held = h.widget.value();
    assert!((7.5..=8.5).contains(&held), "{held}");
    h.dispatch(&up(more));
    assert_eq!(h.widget.value(), held);
    // At the limit the button is off.
    press(&mut h, Key::PageUp);
    assert_eq!(h.widget.value(), 10.);
    let tree = h.accessibility_tree();
    assert!(tree.find_by_name("Increase").unwrap().states.disabled);
}

#[test]
fn a_number_that_the_app_writes_back_leaves_typing_alone() {
    let mut h = host(NumberField::new(0., 9., 0.).with_step(0.1), 240, 80);
    tab(&mut h);
    h.press_keys("secondary-a").unwrap();
    for letter in ["1", ",", "5"] {
        say(&mut h, letter);
        let value = h.widget.value();
        h.widget.set_value(value);
    }
    assert_eq!(h.widget.value(), 1.5);
}

// ---------------------------------------------------------------- RangeSlider

fn price() -> RangeSlider {
    RangeSlider::new(0., 100., 20., 60.)
        .with_step(5.)
        .with_min_gap(10.)
        .with_label("Price")
        .with_format(|v| format!("${v:.0}"))
}
/// Where the value `v` of the scale is.
fn on(h: &mut Host<RangeSlider>, v: f32) -> Point {
    let r = h.layout().bounds;
    let edge = 9.;
    let wide = r.width - edge * 2.;
    Point::new(r.x + edge + wide * v / 100., r.y + 16.)
}

#[test]
fn a_range_passes_the_probe_in_every_setting() {
    audit(360, 200, price);
    audit(360, 260, || price().with_histogram([1., 4., 9., 3., 2.]));
    audit(360, 260, || RangeSlider::new(0., 1., 0., 0.));
}

#[test]
fn a_range_is_dragged_at_either_end_and_as_a_whole() {
    let mut h = host(price(), 448, 160);
    let mut pull = |from: f32, to: f32| {
        let (from, to) = (on(&mut h, from), on(&mut h, to));
        drag(&mut h, from, to);
        h.widget.range()
    };
    assert_eq!(pull(20., 30.), (30., 60.));
    assert_eq!(pull(30., 90.), (50., 60.), "one end cannot pass the other");
    // The middle moves both, and stops at the end of the scale.
    assert_eq!(pull(55., 75.), (70., 80.));
    assert_eq!(pull(75., 300.), (90., 100.));
    assert!(h.widget.take_changed());
}

#[test]
fn a_range_has_two_sliders_for_keys_and_readers() {
    let mut h = host(price(), 448, 160);
    tab(&mut h);
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.widget.range(), (25., 60.));
    press(&mut h, Key::Tab);
    press(&mut h, Key::ArrowLeft);
    assert_eq!(h.widget.range(), (25., 55.));
    // A reader sets the one that is not focused.
    let root = h.layout();
    let Some(from) = find(&root, "Price, from") else {
        panic!("no handle")
    };
    h.perform_accessibility_action(from.id, &rusty_gui::AccessAction::SetValueNumber(5.));
    assert_eq!(h.widget.range(), (5., 55.));
}

// ------------------------------------------------------------ DateRangePicker

fn dates() -> DateRangePicker {
    DateRangePicker::new()
        .with_today(day(5, 20))
        .with_presets([
            ("Last 7 days", DateRange::new(day(5, 14), day(5, 20))),
            ("Last month", DateRange::new(day(4, 1), day(4, 30))),
        ])
        .with_range(DateRange::new(day(5, 14), day(6, 3)))
}
fn tap(h: &mut Host<DateRangePicker>, name: &str) {
    let to = at(h, name).center();
    click(h, to);
}

#[test]
fn dates_pass_the_probe_in_every_setting() {
    audit(720, 520, dates);
    audit(390, 520, dates);
    audit(390, 520, || {
        dates().with_limits(Some(day(5, 5)), Some(day(5, 25)))
    });
}

#[test]
fn two_days_make_a_range_in_any_order() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let mut h = host(dates(), 720, 520);
    tap(&mut h, "Friday, May 22, 2026");
    assert_eq!(
        h.widget.range(),
        Some(DateRange::new(day(5, 14), day(6, 3))),
        "one day alone changes nothing yet"
    );
    assert!(!h.widget.take_changed());
    let to = at(&mut h, "Friday, May 8, 2026").center();
    h.dispatch(&Event::PointerMove(to));
    evidence(&mut h, "dates-half");
    click(&mut h, to);
    let now = h.widget.range();
    assert_eq!(now, Some(DateRange::new(day(5, 8), day(5, 22))));
    assert_eq!(now.map(DateRange::days), Some(15));
    assert!(h.widget.take_changed());
}

#[test]
fn days_can_be_dragged_over_two_months() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let mut h = host(dates(), 720, 520);
    let from = at(&mut h, "Tuesday, May 26, 2026").center();
    let to = at(&mut h, "Tuesday, June 9, 2026").center();
    drag(&mut h, from, to);
    let now = h.widget.range();
    assert_eq!(now, Some(DateRange::new(day(5, 26), day(6, 9))));
}

#[test]
fn a_report_until_today_shows_the_month_before_and_not_the_next() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let picker = DateRangePicker::new()
        .with_today(day(5, 20))
        .with_limits(Some(day(3, 10)), Some(day(5, 20)));
    let mut h = host(picker, 720, 520);
    at(&mut h, "Thursday, April 30, 2026");
    let off = |h: &mut Host<DateRangePicker>, name: &str| {
        let tree = h.layout();
        let node = find(&tree, name).and_then(|n| n.semantics.as_ref());
        node.is_some_and(|s| s.states.disabled)
    };
    assert!(off(&mut h, "Next month") && !off(&mut h, "Previous month"));
    tap(&mut h, "Next month");
    at(&mut h, "Thursday, April 30, 2026");
    tap(&mut h, "Previous month");
    at(&mut h, "Tuesday, March 10, 2026");
    assert!(off(&mut h, "Previous month") && !off(&mut h, "Next month"));
}

#[test]
fn today_is_the_day_on_the_clock_of_the_person() {
    use rusty_gui::civil::{local_time_zone, unix_now};
    let day = || {
        let now = local_time_zone().civil(unix_now());
        SimpleDate::new(now.year, now.month, now.day)
    };
    // Midnight may pass in the middle.
    let (before, today, after) = (day(), Some(SimpleDate::today()), day());
    assert!(cfg!(windows) || today == before || today == after);
}

#[test]
fn days_outside_of_the_limits_cannot_be_taken() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let picker = DateRangePicker::new()
        .with_today(day(5, 20))
        .with_limits(None, Some(day(5, 25)));
    let mut h = host(picker, 390, 520);
    tap(&mut h, "Thursday, May 28, 2026");
    tap(&mut h, "Friday, May 1, 2026");
    assert_eq!(h.widget.range(), None);
    // The keys stop at the last day.
    for _ in 0..4 {
        press(&mut h, Key::ArrowDown);
    }
    press(&mut h, Key::Enter);
    let now = h.widget.range();
    assert_eq!(now, Some(DateRange::new(day(5, 1), day(5, 25))));
}

#[test]
fn dates_work_by_keyboard_alone() {
    let mut h = host(dates(), 390, 520);
    tab(&mut h);
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    press(&mut h, Key::PageDown);
    press(&mut h, Key::Escape);
    assert_eq!(
        h.widget.range(),
        Some(DateRange::new(day(5, 14), day(6, 3))),
        "Escape takes the first day back"
    );
    press(&mut h, Key::Enter);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    let now = h.widget.range();
    assert_eq!(now, Some(DateRange::new(day(6, 15), day(6, 22))));
}

#[test]
fn a_preset_takes_a_span_at_once_and_shows_it() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let mut h = host(dates(), 390, 520);
    tap(&mut h, "Last month");
    let now = h.widget.range();
    assert_eq!(now, Some(DateRange::new(day(4, 1), day(4, 30))));
    at(&mut h, "Wednesday, April 1, 2026");
}

#[test]
fn the_week_begins_where_the_person_lives() {
    // The third of May 2026 is a Sunday: first in the row here, last there.
    let above = |tag: &str, sunday: &str, monday: &str| {
        let _here = locale::scoped(Formats::for_tag(tag));
        let mut h = host(dates(), 390, 520);
        at(&mut h, sunday).y < at(&mut h, monday).y
    };
    assert!(!above(
        "en-US",
        "Sunday, May 3, 2026",
        "Monday, May 4, 2026"
    ));
    assert!(above("en-GB", "Sunday, 3 May 2026", "Monday, 4 May 2026"));
}

// ---------------------------------------------------------------- CommandDial

fn dial() -> CommandDial<Card> {
    CommandDial::new(
        Card::new().with_title("Photo").with_subtitle("Of the sea"),
        [
            DialItem::new("copy", "Copy", IconName::Copy),
            DialItem::new("share", "Share", IconName::ExternalLink),
            DialItem::new("delete", "Delete", IconName::Trash).danger(true),
            DialItem::new("info", "Info", IconName::Info).disabled(true),
        ],
    )
}
fn menu(pos: Point) -> Event {
    Event::ContextMenu { pos }
}

#[test]
fn a_dial_passes_the_probe_in_every_setting() {
    for open in [false, true] {
        audit(480, 420, || {
            let mut dial = dial();
            if open {
                dial.open_at(Point::new(240., 210.));
            }
            dial
        });
    }
}

#[test]
fn a_flick_chooses_and_a_still_hand_leaves_it_open() {
    let mut h = host(dial(), 480, 420);
    let c = Point::new(240., 210.);
    h.dispatch(&menu(c));
    assert!(h.widget.is_open());
    h.layout();
    wait(&mut h, 300.);
    assert!(!h.is_tick_armed());
    h.dispatch(&up(c));
    assert!(h.widget.is_open(), "let go where it began");
    // To the right is the second command.
    click(&mut h, Point::new(c.x + 80., c.y + 10.));
    assert_eq!(h.widget.take_action().as_deref(), Some("share"));
    assert!(!h.widget.is_open());
    // The same with the button held, and further than the circle.
    h.dispatch(&menu(c));
    h.dispatch(&Event::PointerMove(Point::new(c.x + 200., c.y)));
    wait(&mut h, 200.);
    evidence(&mut h, "dial-flick");
    h.dispatch(&up(Point::new(c.x + 200., c.y)));
    assert_eq!(h.widget.take_action().as_deref(), Some("share"));
}

#[test]
fn a_dial_can_be_left_without_a_command() {
    let mut h = host(dial(), 480, 420);
    let c = Point::new(240., 210.);
    for leave in 0..3 {
        h.dispatch(&menu(c));
        h.dispatch(&up(c));
        h.layout();
        match leave {
            0 => press(&mut h, Key::Escape),
            1 => click(&mut h, Point::new(30., 30.)),
            _ => click(&mut h, c),
        }
        assert!(!h.widget.is_open(), "way {leave}");
        assert_eq!(h.widget.take_action(), None);
    }
}

#[test]
fn a_command_that_is_off_does_nothing() {
    let mut h = host(dial(), 480, 420);
    let c = Point::new(240., 210.);
    h.dispatch(&menu(c));
    h.dispatch(&up(c));
    click(&mut h, Point::new(c.x - 80., c.y));
    assert_eq!(h.widget.take_action(), None);
}

#[test]
fn a_dial_works_by_keyboard_alone() {
    let mut h = host(
        CommandDial::new(Button::new("Shape"), dial_items()),
        480,
        420,
    );
    tab(&mut h);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    h.dispatch(&chord(Key::function(10), shift));
    assert!(h.widget.is_open());
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.take_action().as_deref(), Some("two"));
    h.dispatch(&chord(Key::function(10), shift));
    press(&mut h, Key::Character('3'));
    assert_eq!(h.widget.take_action().as_deref(), Some("three"));
}
fn dial_items() -> [DialItem; 3] {
    ["one", "two", "three"].map(|n| DialItem::new(n, n, IconName::Star))
}

#[test]
fn a_dial_opened_at_the_edge_is_drawn_where_it_can_be_used() {
    // A small thing in a large window: the circle stays inside the window, not inside the thing.
    let open = |y| {
        let mut h = Host::new(dial(), theme(true), 480, 420, 1., false).with_padding(Insets {
            top: 340.,
            ..Insets::all(20.)
        });
        h.widget.open_at(Point::new(240., y));
        h.dispatch(&nudge());
        wait(&mut h, 300.);
        let copy = at(&mut h, "Copy");
        h.render();
        // Beside the sign, where the ground of the circle shows.
        let ground = h.read_pixel(Point::new(copy.x + 2., copy.y + 2.));
        assert_eq!(ground, Some(theme(true).palette.surface_overlay), "{y}");
        copy
    };
    // The lowest place where all of the circle is in the window.
    assert_eq!(open(415.), open(292.));
}

#[test]
fn a_dial_has_room_for_eight_commands() {
    let names = [
        ("Copy", IconName::Copy),
        ("Share", IconName::ExternalLink),
        ("Favorite", IconName::Star),
        ("Archive", IconName::Archive),
        ("Delete", IconName::Trash),
        ("Details", IconName::Info),
        ("Edit", IconName::Edit),
        ("Restore", IconName::Refresh),
    ];
    let make = || {
        let items = names.map(|(n, i)| {
            let item = DialItem::new(n, n, i).disabled(n == "Restore");
            item.danger(n == "Delete")
        });
        let mut dial = CommandDial::new(Card::new().with_title("Photo"), items);
        dial.open_at(Point::new(200., 200.));
        dial
    };
    audit(400, 400, make);
    for (dark, compact) in SETTINGS {
        let mut h = Host::new(make(), theme(dark), 400, 400, 2., compact);
        h.dispatch(&nudge());
        wait(&mut h, 200.);
        press(&mut h, Key::Home);
        for _ in 0..if dark { 1 } else { 4 } {
            press(&mut h, Key::ArrowRight);
        }
        evidence(&mut h, &format!("dial-{dark}-{compact}"));
    }
}

#[test]
fn a_click_in_a_corner_opens_a_dial_and_chooses_nothing() {
    // The circle moves away from the corner, so the pointer lies on one of its commands.
    for corner in [(26., 26.), (454., 26.), (454., 394.), (26., 394.)] {
        let mut h = Host::new(dial(), theme(true), 480, 420, 1., false);
        let corner = Point::new(corner.0, corner.1);
        h.dispatch(&nudge());
        h.layout();
        h.dispatch(&menu(corner));
        h.dispatch(&Event::PointerMove(Point::new(corner.x + 2., corner.y)));
        h.dispatch(&up(corner));
        assert_eq!(h.widget.take_action(), None, "{corner:?}");
        assert!(h.widget.is_open());
    }
}

#[test]
fn a_dial_in_a_corner_stays_inside() {
    let mut h = host(dial(), 480, 420);
    h.dispatch(&menu(Point::new(26., 26.)));
    let r = at(&mut h, "Commands");
    assert!(r.x >= 0. && r.y >= 0., "{r:?}");
}

#[test]
fn reopening_a_fractional_cut_keeps_the_saved_endpoints() {
    let mut h = host(
        RangeSlider::new(0., 10., 1.25, 8.75).with_step(0.25),
        448,
        160,
    );
    tab(&mut h);
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.widget.range(), (1.5, 8.75));
}

#[test]
fn the_final_cue_is_reachable_after_a_partial_step() {
    let mut h = host(
        RangeSlider::new(0., 121., 20., 120.)
            .with_step(5.)
            .with_named_markers([(121., "End")]),
        448,
        180,
    );
    tab(&mut h);
    press(&mut h, Key::Tab);
    press(&mut h, Key::PageUp);
    assert_eq!(h.widget.range(), (20., 121.));
    press(&mut h, Key::ArrowLeft);
    assert_eq!(h.widget.range(), (20., 120.));
    press(&mut h, Key::End);
    assert_eq!(h.widget.range(), (20., 121.));
}

#[test]
fn a_later_cue_reopens_a_collapsed_cut() {
    let mut h = host(
        RangeSlider::new(0., 100., 60., 60.).with_markers([20., 60., 80.]),
        448,
        180,
    );
    let pos = on(&mut h, 80.);
    click(&mut h, pos);
    assert_eq!(h.widget.range(), (60., 80.));
}

#[test]
fn the_reader_announces_only_the_range_allowed_by_the_minimum_gap() {
    let mut h = host(price(), 448, 160);
    let tree = h.accessibility_tree();
    for (name, limits) in [("Price, from", (0., 50.)), ("Price, to", (30., 100.))] {
        let Some(rusty_gui::AccessValue::Number { min, max, .. }) =
            tree.find_by_name(name).and_then(|n| n.value.as_ref())
        else {
            panic!("no slider for {name}");
        };
        assert_eq!((*min, *max), limits);
    }
}

// ----------------------------------------------------------------- PathSlider

/// Out along the top, around a hairpin and back below it: 100 there, 20 across, 100 back.
fn hairpin() -> PathSlider {
    PathSlider::new(0., 220., 0.)
        .with_points([(0., 0.), (100., 0.), (100., 20.), (0., 20.)].map(|p| Point::new(p.0, p.1)))
        .with_label("Way")
        .with_stops([(110., "Turn")])
}
/// Where a press gives about this value, and the place of the thumb.
fn place_of(value: f32) -> Point {
    for y in (0..200).step_by(4) {
        for x in (0..300).step_by(4) {
            let mut h = host(hairpin(), 300, 200);
            let p = Point::new(x as f32, y as f32);
            h.dispatch(&down(p));
            // On the line itself, not somewhere beside it.
            if (h.widget.value() - value).abs() < 1.5 {
                return p;
            }
        }
    }
    panic!("no place for {value}");
}

#[test]
fn a_path_slider_passes_the_probe_in_every_setting() {
    audit(300, 200, hairpin);
    audit(300, 120, || {
        PathSlider::new(3., 1., f32::NAN).with_path("M0 0")
    });
    audit(300, 200, || {
        hairpin()
            .with_format(|v| format!("{v:.0} km"))
            .with_done(60.)
    });
}

#[test]
fn a_finger_that_follows_the_path_does_not_fall_over_to_a_part_that_comes_near() {
    let (from, near) = (place_of(10.), place_of(40.));
    let mut h = host(hairpin(), 300, 200);
    let touch = |phase, pos| Event::Touch { id: 1, phase, pos };
    h.dispatch(&touch(TouchPhase::Started, from));
    h.dispatch(&touch(TouchPhase::Moved, near));
    let before = h.widget.value();
    assert!((30. ..=50.).contains(&before), "{before}");
    // The finger slips a little towards the way back, which is worth 170 here.
    h.dispatch(&touch(TouchPhase::Moved, Point::new(near.x, near.y + 26.)));
    assert!(
        (h.widget.value() - before).abs() < 25.,
        "{}",
        h.widget.value()
    );
    assert!(h.widget.is_dragging());
    h.dispatch(&touch(TouchPhase::Ended, near));
    assert!(!h.widget.is_dragging());
    assert!(h.widget.take_changed().is_some());
    assert!(h.widget.take_changed().is_none());
}

#[test]
fn a_path_slider_goes_by_keys_to_its_stops_and_by_a_reader() {
    let mut h = host(hairpin(), 300, 200);
    press(&mut h, Key::Tab);
    press(&mut h, Key::ArrowRight);
    assert_eq!(h.widget.value(), 1.);
    press(&mut h, Key::PageUp);
    assert_eq!((h.widget.value(), h.widget.stop()), (110., Some("Turn")));
    press(&mut h, Key::End);
    assert_eq!(h.widget.value(), 220.);
    press(&mut h, Key::Home);
    assert_eq!(h.widget.take_changed(), Some(0.));
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::SetValueNumber(109.8));
    assert_eq!(h.widget.stop(), Some("Turn"));
    // Escape gives a drag up.
    let at = place_of(10.);
    h.dispatch(&down(at));
    assert_ne!(h.widget.value(), 110.);
    press(&mut h, Key::Escape);
    assert_eq!(h.widget.value(), 110.);
}

#[test]
fn a_value_between_the_steps_keeps_until_the_steps_are_known() {
    let slider = PathSlider::new(0., 14.2, 2.94).with_step(0.02);
    assert!((slider.value() - 2.94).abs() < 0.001, "{}", slider.value());
}

// ------------------------------------------------------------------ PullLever

fn publish() -> PullLever {
    PullLever::new("Publish")
        .with_hint("Pull it to the ring")
        .with_done("It is out")
}
/// Lets time go by in frames.
fn frames<T: Widget>(h: &mut Host<T>, ms: u32) {
    for _ in 0..ms / 16 {
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
    h.layout();
}
/// The middle of the grip of a lever that nobody has pulled, found with the pointer.
fn grip() -> Point {
    for y in (0..160).step_by(4) {
        for x in (0..150).step_by(4) {
            let mut h = host(publish(), 300, 200);
            let p = Point::new(x as f32, y as f32);
            h.dispatch(&down(p));
            h.dispatch(&Event::PointerMove(Point::new(p.x + 30., p.y)));
            if h.widget.pull() > 0. {
                return Point::new(p.x + 8., p.y + 8.);
            }
        }
    }
    panic!("the lever has no grip");
}

#[test]
fn a_lever_passes_the_probe_in_every_setting() {
    audit(300, 200, publish);
    audit(300, 200, || publish().with_danger(true).with_thrown(true));
    audit(130, 130, || {
        PullLever::new("A label that is longer than the lever")
    });
}

#[test]
fn a_lever_acts_only_when_it_is_pulled_all_the_way() {
    let from = grip();
    let mut h = host(publish(), 300, 200);
    h.dispatch(&down(from));
    h.dispatch(&Event::PointerMove(Point::new(150., from.y - 30.)));
    assert!((0.2..0.8).contains(&h.widget.pull()), "{}", h.widget.pull());
    h.dispatch(&up(Point::new(150., from.y - 30.)));
    frames(&mut h, 900);
    assert_eq!((h.widget.pull(), h.widget.take_pulled()), (0., false));
    assert!(!h.is_tick_armed(), "at rest it asks for no frames");
    // To the other side, where the pointer need not let go for it to act.
    h.dispatch(&down(from));
    h.dispatch(&Event::PointerMove(Point::new(299., from.y + 30.)));
    assert!(h.widget.is_thrown() && h.widget.take_pulled());
    assert!(!h.widget.take_pulled());
    let said = h.accessibility_tree();
    assert!(said.iter().any(|n| n.label == "It is out"));
    h.widget.set_thrown(false);
    frames(&mut h, 900);
    assert_eq!(h.widget.pull(), 0.);
}

#[test]
fn a_held_key_pulls_the_lever_and_a_reader_presses_it() {
    for reduced in [false, true] {
        let mut h = if reduced {
            still(publish(), 300, 200)
        } else {
            host(publish(), 300, 200)
        };
        press(&mut h, Key::Tab);
        press(&mut h, Key::Enter);
        frames(&mut h, 400);
        assert!(!h.widget.is_thrown());
        h.dispatch(&key_up(Key::Enter));
        frames(&mut h, 900);
        assert_eq!(h.widget.pull(), 0.);
        press(&mut h, Key::Character(' '));
        frames(&mut h, 1000);
        assert!(h.widget.take_pulled());
    }
    let mut h = host(publish(), 300, 200);
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(h.widget.take_pulled());
    let mut h = host(publish().with_disabled(true), 300, 200);
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(!h.widget.take_pulled());
}
