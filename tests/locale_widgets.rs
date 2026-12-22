//! Date widgets in other regions than the default one.
use rusty_gui::{
    locale::{Formats, scoped},
    platform::headless::HeadlessHost,
    *,
};

fn day(text: &str) -> SimpleDate {
    SimpleDate::parse_iso(text).unwrap()
}

fn twenty_four_hours() -> Formats {
    Formats::for_tag("en-US").with_hour12(false)
}

fn node<'a>(n: &'a LayoutNode, name: &str) -> Option<&'a LayoutNode> {
    let named = n.label == name
        || n.semantics
            .as_ref()
            .is_some_and(|s| s.name.as_deref() == Some(name));
    if named {
        return Some(n);
    }
    n.children.iter().find_map(|c| node(c, name))
}

fn host<W: Widget>(w: W, compact: bool) -> HeadlessHost<W> {
    HeadlessHost::new(w, Theme::default_dark(), 420, 520, 2., compact)
}

/// Every text of a frame, one per line.
fn painted<W: Widget>(h: &mut HeadlessHost<W>) -> String {
    h.layout();
    let mut out = String::new();
    for command in &h.record_scene().commands {
        if let scene::Primitive::TextRun(text) = &command.primitive {
            out.push_str(&text.text);
            out.push('\n');
        }
    }
    out
}

#[test]
fn the_date_field_shows_and_reads_the_regions_own_form() {
    for (formats, hint, shown, typed) in [
        (
            Formats::for_tag("en-US"),
            "MM/DD/YYYY",
            "9/30/2026",
            "10/2/2026",
        ),
        (
            Formats::for_tag("en-GB"),
            "DD/MM/YYYY",
            "30/09/2026",
            "2/10/2026",
        ),
        (
            Formats::for_tag("de-DE"),
            "DD.MM.YYYY",
            "30.9.2026",
            "2.10.2026",
        ),
        (twenty_four_hours(), "MM/DD/YYYY", "9/30/2026", "10/2/2026"),
    ] {
        let _region = scoped(formats);
        let mut h = host(DatePicker::new().with_label("Due"), false);
        h.focused = Some(h.widget.id());
        h.dispatch(&Event::TextInput("99/99".into()));
        assert!(node(&h.layout(), &format!("Invalid date ({hint})")).is_some());
        h.widget.set_date(day("2026-09-30"));
        assert_eq!(h.widget.value(), shown);
        let mut h = host(DatePicker::new().with_label("Due"), false);
        h.focused = Some(h.widget.id());
        h.layout();
        for c in typed.chars() {
            h.dispatch(&Event::TextInput(c.to_string()));
        }
        assert_eq!(h.widget.date(), Some(day("2026-10-02")));
        assert!(!h.widget.is_invalid());
        assert!(h.audit().is_empty(), "{:?}", h.audit());
    }
}

#[test]
fn a_date_keeps_its_meaning_when_the_region_changes() {
    let mut h = host(DatePicker::new().with_label("Due"), false);
    h.widget.set_date(day("2026-03-04"));
    h.layout();
    assert_eq!(h.widget.value(), "3/4/2026");
    let _region = scoped(Formats::for_tag("en-GB"));
    h.layout();
    assert_eq!(h.widget.value(), "04/03/2026");
    assert_eq!(h.widget.date(), Some(day("2026-03-04")));
}

#[test]
fn the_month_begins_its_weeks_where_the_region_does() {
    // March 1, 2026 is a Sunday.
    for (tag, column, home, end) in [
        ("en-US", 0, "2026-03-15", "2026-03-21"),
        ("en-GB", 6, "2026-03-16", "2026-03-22"),
        ("de-DE", 6, "2026-03-16", "2026-03-22"),
        ("ar-EG", 1, "2026-03-14", "2026-03-20"),
    ] {
        let _region = scoped(Formats::for_tag(tag));
        for compact in [false, true] {
            let mut h = host(Calendar::new().with_date(day("2026-03-18")), compact);
            h.focused = Some(h.widget.id());
            let root = h.layout();
            let first = node(&root, "1").unwrap().bounds;
            let left = node(&root, "Previous month").unwrap().bounds.x;
            assert_eq!(
                ((first.x - left) / first.width).round() as i32 >= 5,
                column == 6
            );
            for (key, want) in [(Key::Home, home), (Key::End, end)] {
                h.dispatch(&Event::KeyDown {
                    keypad: false,
                    key,
                    modifiers: Modifiers::default(),
                });
                assert_eq!(h.widget.cursor(), day(want), "{tag}");
            }
            assert!(h.audit().is_empty(), "{tag}: {:?}", h.audit());
        }
    }
}

#[test]
fn a_day_is_announced_in_full() {
    for (tag, name) in [
        ("en-US", "Wednesday, March 18, 2026"),
        ("en-GB", "Wednesday, 18 March 2026"),
        ("de-DE", "Wednesday, 18. March 2026"),
    ] {
        let _region = scoped(Formats::for_tag(tag));
        let mut h = host(Calendar::new().with_date(day("2026-03-18")), false);
        assert!(node(&h.layout(), name).is_some(), "{tag}");
    }
}

#[test]
fn the_agenda_uses_the_regions_clock_and_week() {
    let meeting = || vec![Meeting::new("a", "Review", day("2026-06-18"), 780, 870).unwrap()];
    for (formats, time, first) in [
        (
            Formats::for_tag("en-US"),
            "1:00–2:30 PM",
            "Sunday, June 14, 2026",
        ),
        (
            Formats::for_tag("en-GB"),
            "13:00–14:30",
            "Monday, 15 June 2026",
        ),
        (
            Formats::for_tag("de-DE"),
            "13:00–14:30",
            "Monday, 15. June 2026",
        ),
        (twenty_four_hours(), "13:00–14:30", "Sunday, June 14, 2026"),
    ] {
        let _region = scoped(formats);
        let mut h = host(Agenda::new(day("2026-06-18"), meeting()), false);
        let shown = painted(&mut h);
        assert!(shown.contains(time), "{shown}");
        let week = node(&h.layout(), "Week").unwrap().bounds.center();
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        h.dispatch(&Event::PointerDown {
            pos: week,
            button,
            modifiers,
        });
        h.dispatch(&Event::PointerUp {
            pos: week,
            button,
            modifiers,
        });
        let shown = painted(&mut h);
        assert!(shown.contains(first), "{shown}");
        assert!(h.audit().is_empty(), "{:?}", h.audit());
    }
}
