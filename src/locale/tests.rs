use super::*;

fn at(text: &str) -> CivilDateTime {
    let n = |r: std::ops::Range<usize>| text[r].parse::<u16>().unwrap();
    CivilDateTime {
        year: n(0..4).into(),
        month: n(5..7) as u8,
        day: n(8..10) as u8,
        hour: n(11..13) as u8,
        minute: n(14..16) as u8,
        second: 0,
    }
}

/// Every form of one moment, in a fixed order.
fn every_form(f: &Formats) -> Vec<String> {
    let at = at("2026-01-03 14:05");
    vec![
        f.numeric_date(at),
        f.month_day(at),
        f.date(at),
        f.long_month_day(at),
        f.long_date(at),
        f.weekday_month_day(at),
        f.long_weekday_month_day(at),
        f.full_date(at),
        f.month_year(at),
        f.clock(at),
        f.hour(9),
        f.date_hint(),
    ]
}

#[test]
fn four_regions_write_dates_their_own_way() {
    let us = every_form(&Formats::for_tag("en-US"));
    assert_eq!(
        us,
        [
            "1/3/2026",
            "Jan 3",
            "Jan 3, 2026",
            "January 3",
            "January 3, 2026",
            "Sat, Jan 3",
            "Saturday, January 3",
            "Saturday, January 3, 2026",
            "January 2026",
            "2:05 PM",
            "9 AM",
            "MM/DD/YYYY",
        ]
    );
    assert_eq!(
        every_form(&Formats::for_tag("en-GB")),
        [
            "03/01/2026",
            "3 Jan",
            "3 Jan 2026",
            "3 January",
            "3 January 2026",
            "Sat 3 Jan",
            "Saturday 3 January",
            "Saturday, 3 January 2026",
            "January 2026",
            "14:05",
            "09:00",
            "DD/MM/YYYY",
        ]
    );
    assert_eq!(
        every_form(&Formats::for_tag("de-DE")),
        [
            "3.1.2026",
            "3. Jan",
            "3. Jan 2026",
            "3. January",
            "3. January 2026",
            "Sat 3. Jan",
            "Saturday, 3. January",
            "Saturday, 3. January 2026",
            "January 2026",
            "14:05",
            "09:00",
            "DD.MM.YYYY",
        ]
    );
    // A Mac in the United States with "24-hour time" switched on.
    let mut military = every_form(&Formats::for_tag("en-US").with_hour12(false));
    assert_eq!(military[9..11], ["14:05", "09:00"]);
    military[9..11].clone_from_slice(&us[9..11]);
    assert_eq!(military, us);
}

#[test]
fn midnight_and_noon_read_right() {
    let us = Formats::default();
    assert_eq!(us.time(0, 0), "12:00 AM");
    assert_eq!(us.time(12, 30), "12:30 PM");
    assert_eq!(us.hour(0), "12 AM");
    assert_eq!(us.hour(12), "12 PM");
    assert_eq!(us.minutes(1440), "12:00 AM");
    assert_eq!(us.minutes(1439), "11:59 PM");
    assert_eq!(us.time_range(845, 930), "2:05–3:30 PM");
    assert_eq!(us.time_range(690, 780), "11:30 AM–1:00 PM");
    assert_eq!(us.time_range(1380, 60), "11:00 PM–1:00 AM");
    let gb = Formats::for_tag("en-GB");
    assert_eq!(gb.time_range(845, 930), "14:05–15:30");
    assert_eq!(gb.clone().with_hour12(true).time(14, 5), "2:05 pm");
}

#[test]
fn a_date_shows_its_year_only_when_it_is_another_one() {
    let now = at("2026-05-01 09:00");
    let us = Formats::default();
    assert_eq!(us.short_date(at("2026-01-03 14:05"), now), "Jan 3");
    assert_eq!(us.short_date(at("2025-12-31 14:05"), now), "Dec 31, 2025");
    assert_eq!(us.date_time(at("2026-01-03 14:05")), "Jan 3, 2026, 2:05 PM");
}

#[test]
fn weeks_begin_where_the_region_begins_them() {
    assert_eq!(Formats::for_tag("en-US").week(), [0, 1, 2, 3, 4, 5, 6]);
    let gb = Formats::for_tag("en-GB");
    assert_eq!(gb.week(), [1, 2, 3, 4, 5, 6, 0]);
    assert_eq!((gb.week_column(1), gb.week_column(0)), (0, 6));
    assert_eq!(Formats::for_tag("ar-EG").first_weekday(), 6);
    assert_eq!(gb.with_first_weekday(0).week_column(0), 0);
}

#[test]
fn typed_dates_read_back_in_every_region() {
    for tag in [
        "en-US", "en-GB", "de-DE", "en-CA", "ja-JP", "ko-KR", "hu-HU",
    ] {
        let f = Formats::for_tag(tag);
        for (y, m, d) in [(2026, 1, 3), (2024, 2, 29), (2025, 12, 31)] {
            let date = SimpleDate::new(y, m, d);
            let value = date.unwrap();
            for text in [
                f.numeric_date(value),
                f.date(value),
                f.long_date(value),
                f.full_date(value),
                value.format_iso(),
            ] {
                assert_eq!(f.parse_date(&text), date, "{tag}: {text}");
            }
        }
    }
    let us = Formats::for_tag("en-US");
    assert_eq!(us.parse_date("13/1/2026"), None);
    // Still being typed, or not a date.
    for text in [
        "",
        "1/3",
        "1/3/2",
        "1/3/20",
        "1/3/202",
        "Jan 3",
        "Jan",
        "tomorrow",
        "1/3/20260",
        "2/30/2026",
        "1/2/3/2026",
        "Jan Feb 2026",
        "Jan 3 4 2026",
        "2026-1",
        "१/२/२०२६",
    ] {
        assert_eq!(us.parse_date(text), None, "{text}");
    }
    assert_eq!(us.parse_date(" 01/03/2026 "), SimpleDate::new(2026, 1, 3));
    assert_eq!(
        us.parse_date("sat, january 3 2026"),
        SimpleDate::new(2026, 1, 3)
    );
}

#[test]
fn typed_times_read_with_and_without_a_period() {
    for (text, want) in [
        ("2:05 PM", Some((14, 5))),
        ("2:05\u{a0}pm", Some((14, 5))),
        ("2:05 p.m.", Some((14, 5))),
        ("2pm", Some((14, 0))),
        ("12 am", Some((0, 0))),
        ("12:30 pm", Some((12, 30))),
        ("14:05", Some((14, 5))),
        ("14.05", Some((14, 5))),
        ("1405", Some((14, 5))),
        ("905", Some((9, 5))),
        ("9", Some((9, 0))),
        ("00:00", Some((0, 0))),
        ("", None),
        ("24:00", None),
        ("13 pm", None),
        ("0 am", None),
        ("9:5", None),
        ("9:60", None),
        ("9:", None),
        ("9:05 xm", None),
        ("noon", None),
        ("é1", None),
    ] {
        assert_eq!(Formats::parse_time(text), want, "{text}");
    }
    for tag in ["en-US", "en-GB", "da-DK", "fi-FI"] {
        let f = Formats::for_tag(tag);
        for minutes in (0..1440).step_by(7) {
            assert_eq!(
                Formats::parse_time(&f.minutes(minutes)),
                Some(((minutes / 60) as u8, (minutes % 60) as u8)),
                "{tag}"
            );
        }
    }
}

#[test]
fn tags_of_every_system_name_their_region() {
    for (tag, want) in [
        ("en-US", Some("US")),
        ("en_GB.UTF-8", Some("GB")),
        ("de_DE.UTF-8@euro", Some("DE")),
        ("zh-Hant-TW", Some("TW")),
        ("en_US@rg=gbzzzz", Some("GB")),
        ("en_US@calendar=japanese;rg=dezzzz", Some("DE")),
        ("en-US-u-hc-h23-rg-gbzzzz", Some("GB")),
        ("fr", Some("FR")),
        ("en", Some("US")),
        ("ja", Some("JP")),
        ("C", None),
        ("POSIX", None),
        ("", None),
        ("é", None),
    ] {
        assert_eq!(region_of(tag).as_deref(), want, "{tag}");
    }
    assert_eq!(Formats::for_tag("nonsense"), Formats::default());
}

#[test]
fn every_region_has_complete_patterns() {
    for a in b'A'..=b'Z' {
        for b in b'A'..=b'Z' {
            let region = format!("{}{}", a as char, b as char);
            let f = region::formats(&region);
            assert!(f.numeric.is_numeric_date(), "{region}");
            assert!(f.time.is_time(), "{region}");
            assert!(every_form(&f).iter().all(|t| t.len() >= 3), "{region}");
        }
    }
}

#[test]
fn a_system_answer_that_makes_no_sense_changes_nothing() {
    let mut f = Formats::default();
    for text in [
        "",
        "M/d",
        "d/d/y",
        "MMM d, y",
        "Q y",
        &"d".repeat(80),
        "M/d/y H",
    ] {
        f.set_numeric(text);
    }
    for text in ["", "h:mm", "H:mm a", "mm", "h:mm a d", "K:mm a"] {
        f.set_time(text);
    }
    f.set_periods("上午", "下午");
    f.set_spelled(&[String::new(), "y".into()]);
    assert_eq!(f, Formats::default());
    // The owner's own short date and Windows' spelling of the fields.
    f.set_numeric("yyyy-MM-dd");
    assert_eq!(f.numeric_date(at("2026-01-03 14:05")), "2026-01-03");
    f.set_time("H:mm");
    assert_eq!(f.time(9, 5), "9:05");
}

#[test]
fn a_posix_environment_names_the_region() {
    let read = |pairs: &'static [(&str, &str)]| {
        crate::platform::locale::from_variables(|name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).into())
        })
    };
    let gb = Formats::for_tag("en-GB");
    assert_eq!(
        read(&[("LC_TIME", "en_GB.UTF-8"), ("LANG", "en_US.UTF-8")]),
        gb
    );
    assert_eq!(read(&[("LC_ALL", ""), ("LANG", "en_GB")]), gb);
    assert_eq!(read(&[("LC_ALL", "en_GB"), ("LC_TIME", "de_DE")]), gb);
    assert_eq!(read(&[]), Formats::default());
    assert!(!read(&[("LANG", "C.UTF-8")]).hour12());
}

#[test]
fn a_scope_belongs_to_its_thread() {
    let before = revision();
    let guard = scoped(Formats::for_tag("de-DE"));
    assert_ne!(revision(), before);
    assert_eq!(current().time(14, 5), "14:05");
    {
        let _inner = scoped(Formats::for_tag("en-US"));
        assert_eq!(current().time(14, 5), "2:05 PM");
    }
    assert_eq!(current().time(14, 5), "14:05");
    let other = std::thread::spawn(|| current().time(14, 5)).join().unwrap();
    assert_eq!(other, "2:05 PM");
    drop(guard);
    assert_eq!(current().time(14, 5), "2:05 PM");
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::platform::locale::read_named;

    /// The table that Linux and browsers use says what macOS says.
    #[test]
    fn the_system_agrees_with_the_table() {
        for id in ["en_US", "en_GB", "en_DE", "en_IN", "en_BR", "en_NL"] {
            let system = read_named(id).unwrap();
            let table = Formats::for_tag(id);
            assert_eq!(
                every_form(&system)[1..11],
                every_form(&table)[1..11],
                "{id}"
            );
            assert_eq!(system.first_weekday, table.first_weekday, "{id}");
        }
        // The owner's language does not matter, only the region does.
        let de = read_named("de_DE").unwrap();
        assert_eq!(
            de.full_date(at("2026-01-03 14:05")),
            "Saturday, 3. January 2026"
        );
        assert_eq!(de.periods, ["AM", "PM"]);
        assert_eq!(
            read_named("ja_JP")
                .unwrap()
                .month_day(at("2026-01-03 14:05")),
            "Jan 3"
        );
        assert_eq!(read_named("ar_EG").unwrap().first_weekday, 6);
        let mixed = read_named("en_US@rg=gbzzzz").unwrap();
        assert_eq!(mixed.date(at("2026-01-03 14:05")), "3 Jan 2026");
    }
}
