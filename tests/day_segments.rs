//! Checks for local slices and collision groups.
use rusty_gui::prelude::*;

#[test]
fn local_slices_preserve_identity_and_reject_bad_intervals() {
    let day = SimpleDate::new(2024, 2, 29).unwrap();
    for (a, b) in [(0, 0), (720, 719), (1439, 1441)] {
        assert_eq!(
            DaySegment::new("x", day, a, b).unwrap_err(),
            SegmentError::InvalidTime
        );
    }
    assert_eq!(
        DaySegment::all_day("x", SimpleDate { day: 30, ..day }).unwrap_err(),
        SegmentError::InvalidDate
    );
    let rows = [
        DaySegment::all_day("leave", day).unwrap(),
        DaySegment::new("visit", day, 1420, 1440).unwrap(),
        DaySegment::new("visit", day.add_days(1), 0, 30).unwrap(),
    ];
    let lanes = arrange_day(&rows);
    assert_eq!(lanes.len(), 2);
    assert_eq!(lanes[0].segment.end(), 1440);
    assert_eq!(lanes[1].segment.date(), day.add_days(1));
    assert!(
        lanes
            .iter()
            .all(|l| l.count == 1 && l.segment.key() == "visit")
    );
}

#[test]
fn chains_reuse_exact_ends_and_expand_only_through_unoccupied_columns() {
    let day = SimpleDate::new(2026, 4, 1).unwrap();
    let mut rows = [
        ("a", 0, 80),
        ("c", 0, 20),
        ("b", 0, 20),
        ("d", 20, 40),
        ("e", 40, 100),
        ("f", 70, 90),
        ("g", 100, 110),
    ]
    .map(|(key, a, b)| DaySegment::new(key, day, a, b).unwrap());
    for _ in 0..2 {
        let got: Vec<_> = arrange_day(&rows)
            .iter()
            .map(|l| (l.segment.key(), l.column, l.count, l.span))
            .collect();
        assert_eq!(
            got,
            [
                ("a", 0, 3, 1),
                ("b", 1, 3, 1),
                ("c", 2, 3, 1),
                ("d", 1, 3, 2),
                ("e", 1, 3, 1),
                ("f", 2, 3, 1),
                ("g", 0, 1, 1)
            ]
        );
        rows.reverse();
    }
}

#[test]
fn large_simultaneous_group_keeps_every_occurrence() {
    let date = SimpleDate::new(2026, 1, 1).unwrap();
    let rows: Vec<_> = (0..100_000)
        .map(|n| DaySegment::new(n.to_string(), date, 600, 610).unwrap())
        .collect();
    let lanes = arrange_day(&rows);
    assert_eq!(lanes.len(), rows.len());
    assert_eq!(lanes[0].count, rows.len());
}
