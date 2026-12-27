//! Stable pixel requests, nested constraints and divider interaction.
use Axis::{Horizontal as H, Vertical as V};
use rusty_gui::{AccessAction, AccessActionKind, platform::headless::HeadlessHost, prelude::*};

fn limits(low: f32, high: f32) -> Limits {
    Limits {
        min: Size::new(low, 44.),
        max: Size::new(high, f32::INFINITY),
    }
}
fn near(value: Option<f32>, want: f32) {
    assert!(
        value.is_some_and(|v| (want - v).abs() < 0.01),
        "{value:?}, wanted {want}"
    );
}
fn host(grid: PaneGrid) -> HeadlessHost<PaneGrid> {
    HeadlessHost::new(grid, Theme::default_light(), 960, 480, 2., false)
        .with_padding(Insets::all(0.))
}

#[test]
fn nested_columns_share_the_shortage_then_recover_their_requested_sizes() {
    let mut grid = PaneGrid::new(Text::new("Folders")).with_minimum(Size::new(220., 44.));
    let folders = grid.first_pane();
    let Some(list) = grid.split(folders, H, Text::new("List")) else {
        panic!()
    };
    let Some(reader) = grid.split(list, H, Text::new("Reader")) else {
        panic!()
    };
    assert!(grid.set_limits(folders, limits(120., 210.)));
    assert!(grid.set_limits(list, limits(170., 340.)));
    assert!(grid.size_to(folders, H, 180.));
    assert!(grid.size_to(list, H, 280.));
    let mut h = host(grid);
    h.layout();
    near(h.widget.extent(folders, H), 180.);
    near(h.widget.extent(list, H), 280.);
    assert!(h.widget.unsatisfied_limits().is_empty());
    h.width = 580;
    h.layout();
    near(h.widget.extent(folders, H), 142.);
    near(h.widget.extent(list, H), 170.);
    near(h.widget.extent(reader, H), 220.);
    h.width = 320;
    h.layout();
    assert!(h.widget.unsatisfied_limits().contains(&reader));
    for pane in [list, reader, folders] {
        assert!(h.widget.extent(pane, H).is_some_and(|v| v >= 0.));
    }
    h.width = 960;
    h.layout();
    near(h.widget.extent(folders, H), 180.);
    near(h.widget.extent(list, H), 280.);
    assert!(h.widget.close(list));
    assert!(!h.widget.size_to(list, H, 300.));
    assert!(!h.widget.set_limits(list, Limits::NONE));
    h.layout();
    assert!(h.widget.unsatisfied_limits().is_empty());
    assert_eq!(h.widget.extent(list, H), None);
}

#[test]
fn right_dock_and_bottom_split_survive_maximize_and_rotation() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut grid = PaneGrid::new(Text::new("Body"));
            let body = grid.first_pane();
            let Some(dock) =
                grid.split(body, H, Text::new("A long name ".repeat(20)).ellipsis(true))
            else {
                panic!()
            };
            let Some(bottom) = grid.split(dock, V, Text::new("")) else {
                panic!()
            };
            grid.set_limits(body, limits(140., f32::INFINITY));
            grid.set_limits(dock, limits(84., 240.));
            grid.set_limits(
                bottom,
                Limits {
                    min: Size::new(100., 70.),
                    max: Size::new(200., 150.),
                },
            );
            grid.size_to(dock, H, 210.);
            grid.size_to(bottom, V, 120.);
            let mut h = host(grid);
            h.theme = theme.clone();
            h.compact = compact;
            for width in [840, 320, 390, 840] {
                h.width = width;
                h.layout();
                let bar = if compact { 44. } else { 24. };
                near(
                    h.widget.extent(dock, H),
                    (width as f32 - 140. - bar).min(200.),
                );
                near(h.widget.extent(bottom, V), 120.);
                let issues = h.audit();
                assert!(issues.is_empty(), "{issues:?}");
            }
            h.widget.toggle_maximize(bottom);
            h.layout();
            assert_eq!(h.widget.extent(dock, H), None);
            near(h.widget.extent(bottom, V), 480.);
            h.widget.toggle_maximize(bottom);
            h.layout();
            near(h.widget.extent(bottom, V), 120.);
            near(h.widget.extent(dock, H), 200.);
        }
    }
}

#[test]
fn mouse_keys_finger_and_assistive_resize_share_the_same_stops() {
    let mut grid = PaneGrid::new(Space::fill());
    let first = grid.first_pane();
    let Some(last) = grid.split(first, H, Space::fill()) else {
        panic!()
    };
    grid.set_limits(last, limits(130., 240.));
    grid.size_to(last, H, 180.);
    let mut h = host(grid);
    h.compact = true;
    let divider = h.layout().children[2].clone();
    let pos = divider.bounds.center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerUp {
        pos: Point::new(0., pos.y),
        button,
        modifiers,
    });
    near(h.widget.extent(last, H), 240.);
    h.press_key(Key::End);
    near(h.widget.extent(last, H), 130.);
    let tree = h.accessibility_tree();
    let Some(node) = tree.find_by_name("Resize") else {
        panic!()
    };
    assert!(node.supports(AccessActionKind::Decrement));
    assert!(
        h.perform_accessibility_action(divider.id, &AccessAction::Decrement)
            .handled
    );
    near(h.widget.extent(last, H), 138.);
    let start = h.layout().children[2].bounds.center();
    for (phase, offset) in [
        (TouchPhase::Started, 0.),
        (TouchPhase::Moved, -60.),
        (TouchPhase::Moved, -160.),
        (TouchPhase::Ended, -160.),
    ] {
        h.dispatch(&Event::Touch {
            id: 7,
            phase,
            pos: Point::new(start.x + offset, start.y),
        });
    }
    near(h.widget.extent(last, H), 240.);
    h.width = 1024;
    h.layout();
    near(h.widget.extent(last, H), 240.);
}

#[test]
fn incompatible_maxima_are_reported_and_tiny_views_never_go_negative() {
    let mut grid = PaneGrid::new(Space::fill());
    let first = grid.first_pane();
    let Some(last) = grid.split(first, H, Space::fill()) else {
        panic!()
    };
    for id in [first, last] {
        grid.set_limits(id, limits(80., 180.));
    }
    let mut h = host(grid);
    h.layout();
    assert!(!h.widget.unsatisfied_limits().is_empty());
    h.width = 12;
    for n in h.layout().children {
        assert!(n.bounds.width >= 0. && n.bounds.right() <= 12.);
    }
}

#[test]
fn a_divider_without_room_to_move_offers_no_slider() {
    let mut grid = PaneGrid::new(Text::new("Places"));
    let first = grid.first_pane();
    assert!(grid.split(first, H, Text::new("Page")).is_some());
    grid.set_limits(first, limits(200., 200.));
    let mut h = host(grid);
    h.layout();
    near(h.widget.extent(first, H), 200.);
    assert!(h.accessibility_tree().find_by_name("Resize").is_none());
    assert!(h.audit().is_empty());
    h.widget.set_limits(first, limits(200., 300.));
    h.layout();
    assert!(h.accessibility_tree().find_by_name("Resize").is_some());
}
