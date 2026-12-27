//! Reading anchors and half-open viewport bounds.
use rusty_gui::prelude::*;

#[test]
fn estimated_ranges_are_half_open_and_keys_are_unique() {
    let mut rows = RowPositions::new(32.);
    assert_eq!(rows.visible_range(0., 80.), 0..0);
    assert!(rows.anchor(0.).is_none());
    rows.replace((0..100_000).chain([4, 5]));
    assert_eq!(rows.keys().len(), 100_000);
    assert_eq!(rows.visible_range(32., 64.), 1..3);
    assert_eq!(rows.visible_range(34., 0.), 1..1);
    assert_eq!(rows.visible_range(3_199_999., 10.), 99_999..100_000);
    assert_eq!(rows.reveal(&50, RowAlign::Center, 96.), Some(49. * 32.));
    assert_eq!(rows.reveal(&99_999, RowAlign::Start, 96.), Some(3_199_904.));
}

#[test]
fn a_late_picture_and_reflow_keep_the_partial_row_in_place() {
    let mut rows = RowPositions::new(40.);
    rows.set_width(390.);
    rows.replace([1, 2, 3, 4]);
    let anchor = rows.anchor(95.).unwrap();
    assert_eq!((*anchor.key(), anchor.inset()), (3, 15.));
    rows.measure(&1, 640.);
    assert_eq!(rows.restore(&anchor), Some(695.));
    rows.replace([0, 2, 1, 3, 4]);
    rows.set_width(390.);
    assert_eq!(rows.restore(&anchor), Some(735.));
    rows.set_width(320.);
    assert_eq!(rows.restore(&anchor), Some(135.));
    rows.replace([0, 4, 2, 1]);
    assert_eq!(rows.restore(&anchor), Some(40.));
    rows.replace([0, 1]);
    assert_eq!(rows.restore(&anchor), Some(40.));
    rows.replace([9]);
    assert_eq!(rows.restore(&anchor), None);
}

#[test]
fn fractional_heights_round_trip_when_opening_far_into_a_history() {
    let mut rows = RowPositions::new(48.1);
    rows.replace(0..100_000);
    let y = rows.reveal(&75_002, RowAlign::Start, 640.).unwrap();
    let anchor = rows.anchor(y).unwrap();
    assert_eq!((*anchor.key(), anchor.inset()), (75_002, 0.));
    assert_eq!(rows.visible_range(y, rows.top(75_003) - y), 75_002..75_003);
}
