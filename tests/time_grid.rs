//! Local schedule layout and navigation.
mod schedule;
use rusty_gui::{platform::headless::HeadlessHost, *};
use schedule::*;

fn grid() -> TimeGrid {
    let d = date();
    let mut grid = TimeGrid::new((0..7).map(|i| d.add_days(i)));
    grid.set_segments(vec![
        DaySegment::all_day("day", d).unwrap().with_title("Travel"),
        DaySegment::new("left", d, 480, 590)
            .unwrap()
            .with_title("Design"),
        DaySegment::new("right", d, 550, 670)
            .unwrap()
            .with_title("Review → ".repeat(30)),
        DaySegment::new("short", d, 720, 725)
            .unwrap()
            .with_title("Call"),
    ]);
    grid.set_now(d, 600);
    grid
}
#[test]
fn pinned_header_and_clipped_columns_survive_scroll_and_resize() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut h = HeadlessHost::new(
                grid(),
                theme.clone(),
                if compact { 390 } else { 1120 },
                720,
                2.,
                compact,
            )
            .with_padding(Insets::ZERO);
            let n = h.layout();
            check(&mut h);
            let travel = n
                .children
                .iter()
                .find(|c| c.label.starts_with("Travel"))
                .unwrap();
            assert!(h.widget.now_y().is_some());
            h.widget.reveal(560);
            h.width = if compact { 320 } else { 920 };
            let n = h.layout();
            check(&mut h);
            let a = n
                .children
                .iter()
                .find(|c| c.label.starts_with("Design"))
                .unwrap();
            let b = n
                .children
                .iter()
                .find(|c| c.label.starts_with("Review"))
                .unwrap();
            assert!(a.bounds.right() <= b.bounds.x);
            assert_eq!(
                n.children
                    .iter()
                    .find(|c| c.label.starts_with("Travel"))
                    .unwrap()
                    .bounds
                    .y,
                travel.bounds.y
            );
            tap(&mut h, b.bounds.center(), compact);
            assert_eq!(
                h.widget.take_action(),
                Some(GridHit::Event("right".into(), date()))
            );
            assert!(
                h.perform_accessibility_action(a.id, &AccessAction::Press)
                    .handled
            );
            assert_eq!(
                h.widget.take_action(),
                Some(GridHit::Event("left".into(), date()))
            );
            h.widget.reveal(1200);
            h.layout();
            assert_eq!(h.widget.now_y(), None);
        }
    }
}
#[test]
fn empty_grid_and_keyboard_cursor_expose_local_slots() {
    let mut h = HeadlessHost::new(
        TimeGrid::new([date()]),
        Theme::default_dark(),
        600,
        600,
        2.,
        false,
    );
    h.widget.reveal(480);
    h.layout();
    key(&mut h, Key::Tab);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_action(),
        Some(GridHit::Slot(TimeSlot::new(date(), 510)))
    );
    let p = h.widget.viewport().center();
    assert!(matches!(h.widget.hit(p), Some(GridHit::Slot(_))));
    check(&mut h);
    let mut empty = HeadlessHost::new(
        TimeGrid::new([]),
        Theme::default_light(),
        320,
        600,
        2.,
        true,
    );
    check(&mut empty);
    assert_eq!(empty.widget.hit(p), None);
}
#[test]
fn compact_date_switch_and_tiny_events_have_named_actions() {
    let mut h = HeadlessHost::new(grid(), Theme::default_light(), 390, 820, 2., true);
    h.widget.reveal(700);
    let root = h.layout();
    let short = root
        .children
        .iter()
        .find(|c| c.label.starts_with("Call"))
        .unwrap();
    assert!(short.bounds.height >= 44.);
    let next = root
        .children
        .iter()
        .find(|c| c.label == "Next day")
        .unwrap();
    tap(&mut h, next.bounds.center(), true);
    assert_eq!(h.widget.cursor().date, date().add_days(1));
    check(&mut h);
}

#[test]
fn unbounded_phone_page_owns_the_only_vertical_scroll() {
    let mut host = HeadlessHost::new(grid(), Theme::default_dark(), 390, 720, 2., true)
        .with_padding(Insets::ZERO);
    let size = host.widget.measure(
        Constraints::loose(Size::new(390., f32::INFINITY)),
        &host.context(),
    );
    host.height = size.height.ceil() as u32;
    host.layout();
    let pos = host.widget.viewport().center();
    let response = host.dispatch(&Event::Scroll {
        pos,
        delta_x: 0.,
        delta_y: 80.,
        modifiers: Modifiers::default(),
    });
    assert!(!response.handled);
    check(&mut host);
}

#[test]
fn a_clock_change_skips_the_missing_hour_for_pointer_keyboard_and_reader() {
    let day = SimpleDate::new(2026, 3, 8).unwrap();
    let other = day.add_days(1);
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut grid = TimeGrid::new([day, other]);
            grid.set_gap(day, 120..180);
            grid.set_gap(other, 240..270);
            grid.set_segments(vec![
                DaySegment::new("shift", day, 105, 185)
                    .unwrap()
                    .with_editable(true),
            ]);
            grid.reveal(90);
            let mut h = HeadlessHost::new(
                grid,
                theme.clone(),
                if compact { 320 } else { 900 },
                680,
                2.,
                compact,
            );
            let tree = h.accessibility_tree();
            let gap = tree
                .iter()
                .find(|n| n.label.contains("Clock change"))
                .unwrap();
            assert_eq!(gap.access_role, AccessRole::StaticText);
            assert!(gap.label.contains(&locale::current().time_range(120, 180)));
            let p = Point::new(
                gap.bounds.center().x,
                gap.bounds.y + gap.bounds.height * 0.6,
            );
            check(&mut h);
            tap(&mut h, p, compact);
            assert!(h.widget.take_action().is_none());
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            h.dispatch(&Event::PointerDown {
                pos: p,
                button,
                modifiers,
            });
            let after = Point::new(p.x, gap.bounds.bottom() + gap.bounds.height / 4.);
            h.dispatch(&Event::PointerMove(after));
            h.dispatch(&Event::PointerUp {
                pos: after,
                button,
                modifiers,
            });
            assert!(h.widget.take_intent().is_none());
            assert_eq!(
                h.widget.hit(after),
                Some(GridHit::Slot(TimeSlot::new(day, 180)))
            );

            let slot = tree
                .iter()
                .find(|n| n.label.starts_with("New event"))
                .unwrap()
                .id;
            h.perform_accessibility_action(slot, &AccessAction::Focus);
            key(&mut h, Key::ArrowDown);
            assert_eq!(h.widget.cursor(), TimeSlot::new(day, 180));
            key(&mut h, Key::ArrowUp);
            assert_eq!(h.widget.cursor().minute, 90);
            h.perform_accessibility_action(slot, &AccessAction::Increment);
            h.perform_accessibility_action(slot, &AccessAction::Press);
            assert_eq!(
                h.widget.take_action(),
                Some(GridHit::Slot(TimeSlot::new(day, 180)))
            );
            h.widget.set_segments(vec![]);
            h.widget.set_gap(day, 0..0);
            h.layout();
            tap(&mut h, p, compact);
            assert_eq!(
                h.widget.take_action(),
                Some(GridHit::Slot(TimeSlot::new(day, 150)))
            );
            h.widget.set_day(other);
            h.widget.reveal(240);
            h.layout();
            assert_eq!(h.widget.cursor(), TimeSlot::new(other, 270));
            check(&mut h);
        }
    }
}
