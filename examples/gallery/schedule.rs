//! A week of appointments in local civil time.
use rusty_gui::prelude::*;

pub fn anchor() -> SimpleDate {
    SimpleDate {
        year: 2026,
        month: 4,
        day: 15,
    }
}
pub fn occurrences() -> Vec<DaySegment> {
    let mut rows = vec![];
    for (i, (day, start, end, title, source)) in [
        (-13, 600, 660, "Interviews", 2),
        (-9, 720, 780, "Team lunch", 4),
        (-7, 540, 585, "Planning", 3),
        (-5, 900, 960, "Open studio", 1),
        (-2, 540, 630, "Planning", 1),
        (-2, 810, 900, "Map review", 4),
        (-1, 610, 690, "Interviews", 2),
        (-1, 840, 930, "Studio time", 1),
        (0, 540, 630, "Research", 2),
        (0, 570, 660, "Review", 4),
        (0, 725, 780, "Lunch", 1),
        (0, 840, 930, "Prototype", 3),
        (1, 510, 600, "Design sync", 0),
        (1, 690, 780, "Field notes", 4),
        (2, 660, 720, "Demo", 2),
        (5, 540, 630, "Planning", 1),
        (7, 900, 960, "Book club", 3),
        (9, 840, 930, "Review", 2),
        (13, 600, 690, "Studio time", 1),
    ]
    .into_iter()
    .enumerate()
    {
        let Ok(segment) = DaySegment::new(i.to_string(), anchor().add_days(day), start, end) else {
            continue;
        };
        let mut s = segment
            .with_title(title)
            .with_source(source)
            .with_editable(true);
        if day == 5 {
            s = s.with_state(SegmentState::Declined)
        }
        rows.push(s);
    }
    for (day, title, source) in [
        (-4, "Site visit", 0),
        (0, "Launch day", 3),
        (2, "Travel", 1),
        (3, "Travel", 1),
        (12, "Workshop", 4),
    ] {
        if let Ok(segment) = DaySegment::all_day(title, anchor().add_days(day)) {
            rows.push(segment.with_title(title).with_source(source));
        }
    }
    rows
}
pub fn month() -> EventMonth {
    let mut month = EventMonth::new(anchor());
    month.set_today(anchor());
    month.set_segments(occurrences());
    month
}

pub fn grid() -> TimeGrid {
    let mut grid = TimeGrid::new((-2..=4).map(|n| anchor().add_days(n)));
    grid.set_segments(occurrences());
    grid.set_now(anchor(), 677);
    grid
}

pub fn time() -> TimeField {
    let mut field =
        TimeField::new((*rusty_gui::locale::current()).clone()).with_label("Start time");
    field.set_time(547);
    field
}

pub fn guests() -> BusyRows {
    let mut people = BusyRows::new(540..1020);
    people.set_rows(vec![
        BusyRow::new("a", "Ada Lovelace").with_busy([(540, 600), (735, 780), (900, 970)]),
        BusyRow::new("g", "Grace Hopper").with_busy([(615, 705), (840, 900)]),
        BusyRow::new("m", "Mary Jackson").with_busy([]),
        BusyRow::new("k", "Katherine Johnson").with_status(BusyStatus::Pending),
        BusyRow::new("d", "Dorothy Vaughan").with_status(BusyStatus::Unknown),
        BusyRow::new("t", "Alan Turing").with_status(BusyStatus::Failed),
    ]);
    people
}
