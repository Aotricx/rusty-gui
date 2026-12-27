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
