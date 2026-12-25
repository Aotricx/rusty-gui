//! Civil time: calendar math, TZif parsing (including the POSIX footer), offsets, formatting.

use rusty_gui::civil::*;

fn header(version: u8, counts: [u32; 6]) -> Vec<u8> {
    let mut h = b"TZif".to_vec();
    h.push(version);
    h.extend_from_slice(&[0; 15]);
    for c in counts {
        h.extend_from_slice(&c.to_be_bytes());
    }
    h
}

/// A v2 file shaped like America/New_York for 2020 with a POSIX footer.
fn new_york(footer: &str) -> Vec<u8> {
    // counts order: isutcnt, isstdcnt, leapcnt, timecnt, typecnt, charcnt
    let mut f = header(b'2', [0, 0, 0, 0, 1, 4]);
    f.extend_from_slice(&(-18000i32).to_be_bytes());
    f.extend_from_slice(&[0, 0]);
    f.extend_from_slice(b"EST\0");
    f.extend(header(b'2', [0, 0, 0, 2, 2, 8]));
    for t in [1_583_650_800i64, 1_604_210_400] {
        f.extend_from_slice(&t.to_be_bytes());
    }
    f.extend_from_slice(&[1, 0]);
    f.extend_from_slice(&(-18000i32).to_be_bytes());
    f.extend_from_slice(&[0, 0]);
    f.extend_from_slice(&(-14400i32).to_be_bytes());
    f.extend_from_slice(&[1, 4]);
    f.extend_from_slice(b"EST\0EDT\0");
    f.extend_from_slice(format!("\n{footer}\n").as_bytes());
    f
}

fn unix(y: i32, m: u8, d: u8, h: u8, mi: u8, s: u8) -> i64 {
    CivilDateTime {
        year: y,
        month: m,
        day: d,
        hour: h,
        minute: mi,
        second: s,
    }
    .to_unix(0)
}

#[test]
fn calendar_math_round_trips_and_handles_leap_years() {
    assert_eq!(days_from_civil(1970, 1, 1), 0);
    assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    for d in (-800_000..800_000).step_by(997) {
        let (y, m, day) = civil_from_days(d);
        assert_eq!(days_from_civil(y, m, day), d);
    }
    assert!(is_leap_year(2000) && !is_leap_year(1900) && is_leap_year(2028));
    assert_eq!(days_in_month(2028, 2), 29);
    assert_eq!(days_in_month(2027, 2), 28);
    assert_eq!(days_in_month(2027, 13), 0);
    let t = CivilDateTime::from_unix(1_000_000_000, 0);
    assert_eq!(
        (t.year, t.month, t.day, t.hour, t.minute, t.second),
        (2001, 9, 9, 1, 46, 40)
    );
    assert_eq!(t.weekday(), 0, "2001-09-09 was a Sunday");
    assert_eq!(t.to_unix(0), 1_000_000_000);
    let shifted = CivilDateTime::from_unix(1_000_000_000, -5 * 3600 - 30 * 60);
    assert_eq!((shifted.day, shifted.hour, shifted.minute), (8, 20, 16));
    assert_eq!(shifted.to_unix(-5 * 3600 - 30 * 60), 1_000_000_000);
    assert_eq!(
        CivilDateTime::from_unix(-1, 0).format_iso(),
        "1969-12-31T23:59:59"
    );
}

#[test]
fn formatting_helpers_are_stable() {
    let t = CivilDateTime::from_unix(unix(2026, 12, 18, 15, 7, 3), 0);
    assert_eq!(t.format_iso(), "2026-12-18T15:07:03");
    assert_eq!(t.format_iso_date(), "2026-12-18");
    assert_eq!(t.format_clock(false), "15:07");
    assert_eq!(t.format_clock(true), "3:07 PM");
    assert_eq!(
        CivilDateTime::from_unix(unix(2026, 1, 2, 0, 5, 0), 0).format_clock(true),
        "12:05 AM"
    );
    assert_eq!(
        CivilDateTime::from_unix(unix(2026, 1, 2, 12, 0, 0), 0).format_clock(true),
        "12:00 PM"
    );
    assert_eq!(t.format_month_day(), "Dec 18");
    assert_eq!(t.format_date(), "Dec 18, 2026");
    assert_eq!(t.format_long_date(), "Friday, December 18, 2026");
    assert_eq!(
        (month_name(2), month_abbrev(9), weekday_abbrev(6)),
        ("February", "Sep", "Sat")
    );
    assert_eq!(
        (month_name(0), month_abbrev(13), weekday_abbrev(7)),
        ("", "", "")
    );
    assert_eq!(format_utc_offset(-18000), "-05:00");
    assert_eq!(format_utc_offset(19800), "+05:30");
    assert_eq!(format_utc_offset(0), "+00:00");
    assert_eq!(format_age(5), "now");
    assert_eq!(format_age(300), "5m");
    assert_eq!(format_age(7200), "2h");
    assert_eq!(format_age(3 * 86_400), "3d");
    assert_eq!(format_age(21 * 86_400), "3w");
    assert_eq!(format_age(800 * 86_400), "2y");
    assert_eq!(format_duration(45), "45s");
    assert_eq!(format_duration(247), "4m 07s");
    assert_eq!(format_duration(3900), "1h 05m");
    assert_eq!(format_duration(-3), "0s");
}

#[test]
fn relative_day_labels_follow_the_zone_not_utc() {
    let zone = TimeZone::fixed(-8 * 3600);
    let now = unix(2026, 12, 18, 3, 0, 0); // Dec 17, 19:00 local
    let label = |then: i64| format_relative_day(now, then, &zone, false);
    assert_eq!(label(unix(2026, 12, 18, 1, 30, 0)), "17:30");
    assert_eq!(label(unix(2026, 12, 17, 5, 0, 0)), "Yesterday");
    assert_eq!(label(unix(2026, 12, 14, 20, 0, 0)), "Monday");
    assert_eq!(label(unix(2026, 6, 3, 20, 0, 0)), "Jun 3");
    assert_eq!(label(unix(2025, 6, 3, 20, 0, 0)), "Jun 3, 2025");
    assert_eq!(label(now + 3600), "20:00", "future times show the clock");
}

#[test]
fn parses_tzif_transitions_and_footer() {
    let zone = TimeZone::parse_tzif(&new_york("EST5EDT,M3.2.0,M11.1.0")).expect("valid tzif");
    assert_eq!(
        zone.offset_at(unix(2019, 12, 1, 0, 0, 0)),
        -18000,
        "before first transition"
    );
    assert_eq!(zone.offset_at(1_583_650_799), -18000);
    assert_eq!(zone.offset_at(1_583_650_800), -14400);
    assert_eq!(zone.offset_at(unix(2020, 7, 1, 0, 0, 0)), -14400);
    assert_eq!(zone.offset_at(1_604_210_400), -18000);
    // Beyond the table the footer rule applies.
    assert_eq!(zone.offset_at(unix(2026, 12, 18, 0, 0, 0)), -18000);
    assert_eq!(zone.offset_at(unix(2026, 7, 1, 0, 0, 0)), -14400);
    let start = unix(2027, 3, 14, 7, 0, 0); // second Sunday in March, 02:00 EST
    assert_eq!(zone.offset_at(start - 1), -18000);
    assert_eq!(zone.offset_at(start), -14400);
    let end = unix(2027, 11, 7, 6, 0, 0); // first Sunday in November, 02:00 EDT
    assert_eq!(zone.offset_at(end - 1), -14400);
    assert_eq!(zone.offset_at(end), -18000);
    assert_eq!(zone.civil(unix(2026, 7, 4, 16, 0, 0)).hour, 12);
}

#[test]
fn footer_rules_cover_southern_hemisphere_quoted_names_and_fixed_zones() {
    let south = TimeZone::parse_tzif(&new_york("AEST-10AEDT,M10.1.0,M4.1.0/3")).expect("valid");
    // Beyond the table: January is summer (+11), July is winter (+10).
    assert_eq!(south.offset_at(unix(2030, 1, 15, 0, 0, 0)), 39_600);
    assert_eq!(south.offset_at(unix(2030, 7, 15, 0, 0, 0)), 36_000);
    let quoted = TimeZone::parse_tzif(&new_york("<+0530>-5:30")).expect("valid");
    assert_eq!(quoted.offset_at(unix(2030, 7, 15, 0, 0, 0)), 19_800);
    let julian = TimeZone::parse_tzif(&new_york("XXX3YYY,J60/0,J300/0")).expect("valid");
    assert_eq!(julian.offset_at(unix(2030, 6, 1, 12, 0, 0)), -7200);
    assert_eq!(julian.offset_at(unix(2030, 12, 1, 12, 0, 0)), -10_800);
    let fixed = TimeZone::fixed(3600);
    assert_eq!(fixed.offset_at(0), 3600);
    assert_eq!(TimeZone::utc().offset_at(123), 0);
    // Footer that cannot be parsed is ignored rather than rejecting the file.
    let junk = TimeZone::parse_tzif(&new_york("???")).expect("valid");
    assert_eq!(junk.offset_at(unix(2030, 7, 15, 0, 0, 0)), -18000);
}

#[test]
fn rejects_malformed_tzif() {
    assert!(TimeZone::parse_tzif(b"").is_none());
    assert!(TimeZone::parse_tzif(b"not a zone file at all, definitely not").is_none());
    let good = new_york("EST5EDT,M3.2.0,M11.1.0");
    for cut in [10, 44, 60, good.len() / 2, good.len() - 30] {
        // Truncation must never panic; most cuts are rejected.
        let _ = TimeZone::parse_tzif(&good[..cut]);
    }
    assert!(TimeZone::parse_tzif(&good[..60]).is_none());
    // An index that points past the type table is rejected.
    let mut bad = good.clone();
    let at = bad.windows(2).position(|w| w == [1, 0]).expect("indices");
    bad[at] = 9;
    assert!(TimeZone::parse_tzif(&bad).is_none());
}

#[test]
fn version_one_files_parse_without_a_footer() {
    let mut f = header(b'\0', [0, 0, 0, 1, 2, 8]);
    f.extend_from_slice(&1_000_000i32.to_be_bytes());
    f.push(1);
    f.extend_from_slice(&3600i32.to_be_bytes());
    f.extend_from_slice(&[0, 0]);
    f.extend_from_slice(&7200i32.to_be_bytes());
    f.extend_from_slice(&[1, 4]);
    f.extend_from_slice(b"AAA\0BBB\0");
    let zone = TimeZone::parse_tzif(&f).expect("valid v1");
    assert_eq!(zone.offset_at(0), 3600);
    assert_eq!(zone.offset_at(1_000_000), 7200);
    assert_eq!(zone.offset_at(i64::MAX), 7200);
}

#[test]
fn local_offset_is_sane_on_this_machine() {
    let now = unix_now();
    assert!(now > 1_700_000_000);
    let offset = local_utc_offset(now);
    assert!((-14 * 3600..=14 * 3600).contains(&offset));
    assert_eq!(local_utc_offset_now() % 60, 0, "offsets are whole minutes");
    assert_eq!(local_time_zone().offset_at(now), offset);
}

/// Times were in UTC on Windows, which has no `/etc/localtime`.
#[cfg(windows)]
#[test]
fn local_times_are_those_of_the_windows_settings() {
    let moments = [946_684_800, 1_152_000_000, 1_768_000_000, 1_783_000_000];
    let list = moments.map(|at: i64| at.to_string()).join(",");
    let script = format!(
        "foreach ($at in {list}) {{ [TimeZoneInfo]::Local.GetUtcOffset(\
         [DateTimeOffset]::FromUnixTimeSeconds($at)).TotalSeconds }}"
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .expect("PowerShell");
    let text = String::from_utf8_lossy(&out.stdout);
    let system: Vec<i32> = text.lines().filter_map(|l| l.trim().parse().ok()).collect();
    assert_eq!(moments.map(local_utc_offset).to_vec(), system);
}
