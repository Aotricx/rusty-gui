//! `BalancedGrid` behavior: pure row balancing and geometry, keyed identity across reorder and
//! resize, minimum-size scrolling, pointer/keyboard/IME routing, and four-mode probe audits.

use std::cell::RefCell;
use std::rc::Rc;

use rusty_gui::layout_engine::{
    BALANCED_MAX_COLUMNS, BalancedSpec, GridDirection, balanced_placements, balanced_row_lengths,
    solve_balanced_grid,
};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{
    BalancedGrid, Button, Canvas, Card, Constraints, Event, EventResponse, ImeEvent, Insets, Key,
    LayoutNode, Modifiers, MouseButton, Point, Rect, Size, TextBox, Theme, UiContext, Widget,
    WidgetId, WidgetRole,
};

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

// ---------------------------------------------------------------- pure balancing

#[test]
fn row_lengths_follow_the_balanced_rule() {
    let expect: &[(usize, &[usize])] = &[
        (0, &[]),
        (1, &[1]),
        (2, &[2]),
        (3, &[2, 1]),
        (4, &[2, 2]),
        (5, &[3, 2]),
        (6, &[3, 3]),
        (7, &[4, 3]),
        (10, &[5, 5]),
        (11, &[6, 5]),
        (12, &[6, 6]),
        (13, &[5, 4, 4]),
        (19, &[5, 5, 5, 4]),
    ];
    for &(count, rows) in expect {
        assert_eq!(
            balanced_row_lengths(count, BALANCED_MAX_COLUMNS),
            rows,
            "{count}"
        );
    }
    for count in 0..=60 {
        let rows = balanced_row_lengths(count, BALANCED_MAX_COLUMNS);
        assert_eq!(rows.iter().sum::<usize>(), count);
        assert!(rows.iter().all(|&r| r <= BALANCED_MAX_COLUMNS));
        assert!(rows.windows(2).all(|w| w[0] >= w[1] && w[0] - w[1] <= 1));
        if count >= 3 {
            assert!(rows.len() >= 2, "{count} items must use at least two rows");
        }
    }
}

#[test]
fn row_lengths_respect_a_smaller_column_cap() {
    assert_eq!(balanced_row_lengths(2, 1), vec![1, 1]);
    assert_eq!(balanced_row_lengths(5, 2), vec![2, 2, 1]);
    assert_eq!(balanced_row_lengths(4, 0), vec![1, 1, 1, 1]);
}

#[test]
fn placements_match_the_shared_track_model() {
    // 5 items: rows [3, 2] on lcm(3, 2) = 6 tracks.
    let p = balanced_placements(5, BALANCED_MAX_COLUMNS);
    assert_eq!(p.rows, vec![3, 2]);
    assert_eq!(p.columns, 6);
    let cells: Vec<_> = p.cells.iter().map(|c| (c.row, c.column, c.span)).collect();
    assert_eq!(
        cells,
        vec![(0, 0, 2), (0, 2, 2), (0, 4, 2), (1, 0, 3), (1, 3, 3)]
    );
    assert_eq!(balanced_placements(0, 6).columns, 1);
    assert!(balanced_placements(0, 6).cells.is_empty());
}

#[test]
fn geometry_fills_bounds_with_token_gaps() {
    let spec = BalancedSpec::new(12.0, Size::new(100.0, 80.0));
    let bounds = Rect::new(10.0, 20.0, 912.0, 612.0);
    let g = solve_balanced_grid(&spec, 5, bounds);
    assert_eq!(g.rects.len(), 5);
    assert_eq!(g.content, bounds);
    assert!(!g.overflows_x() && !g.overflows_y());
    // Row heights: (612 - 12) / 2 = 300. Row 0 widths: (912 - 24) / 3 = 296.
    let r0 = g.rects[0];
    assert!(approx(r0.x, 10.0) && approx(r0.y, 20.0));
    assert!(approx(r0.width, 296.0) && approx(r0.height, 300.0));
    assert!(approx(g.rects[1].x, 10.0 + 296.0 + 12.0));
    assert!(approx(g.rects[2].right(), bounds.right()));
    // Row 1 widths: (912 - 12) / 2 = 450.
    assert!(approx(g.rects[3].y, 20.0 + 300.0 + 12.0));
    assert!(approx(g.rects[3].width, 450.0));
    assert!(approx(g.rects[4].right(), bounds.right()));
    assert!(approx(g.rects[4].bottom(), bounds.bottom()));
    for (i, a) in g.rects.iter().enumerate() {
        for b in &g.rects[i + 1..] {
            assert!(!a.overlaps(b, 0.01), "{a:?} overlaps {b:?}");
        }
    }
}

#[test]
fn geometry_hit_tests_half_open_and_skips_gaps() {
    // Disable the compact breakpoint so a narrow test viewport keeps the desktop rule.
    let spec = BalancedSpec::new(10.0, Size::new(10.0, 10.0)).with_compact_below(0.0);
    let g = solve_balanced_grid(&spec, 2, Rect::new(0.0, 0.0, 210.0, 100.0));
    // Two cells of 100 wide with a 10px gap.
    assert_eq!(g.hit_test(Point::new(0.0, 0.0)), Some(0));
    assert_eq!(g.hit_test(Point::new(99.9, 50.0)), Some(0));
    assert_eq!(
        g.hit_test(Point::new(100.0, 50.0)),
        None,
        "gap belongs to nobody"
    );
    assert_eq!(g.hit_test(Point::new(110.0, 50.0)), Some(1));
    assert_eq!(
        g.hit_test(Point::new(210.0, 50.0)),
        None,
        "right edge is exclusive"
    );
    assert_eq!(
        g.hit_test(Point::new(50.0, 100.0)),
        None,
        "bottom edge is exclusive"
    );
}

#[test]
fn minimum_sizes_overflow_into_scrollable_content() {
    let spec = BalancedSpec::new(8.0, Size::new(200.0, 150.0));
    // 12 items: rows [6, 6] need 6*200 + 5*8 = 1240 wide and 2*150 + 8 = 308 tall.
    let g = solve_balanced_grid(&spec, 12, Rect::new(0.0, 0.0, 1000.0, 600.0));
    assert!(g.overflows_x() && !g.overflows_y());
    assert!(approx(g.content.width, 1240.0) && approx(g.content.height, 600.0));
    assert!(g.rects.iter().all(|r| r.width + 0.01 >= 200.0));
    let min = spec.min_content_size(12, 1000.0);
    assert!(approx(min.width, 1240.0) && approx(min.height, 308.0));
}

#[test]
fn compact_viewports_cap_columns_and_scroll_vertically() {
    let spec = BalancedSpec::new(8.0, Size::new(120.0, 100.0)).with_compact_max_columns(1);
    let g = solve_balanced_grid(&spec, 4, Rect::new(0.0, 0.0, 390.0, 300.0));
    assert_eq!(g.placements.rows, vec![1, 1, 1, 1]);
    assert!(g.overflows_y() && !g.overflows_x());
    assert!(approx(g.content.height, 4.0 * 100.0 + 3.0 * 8.0));
    assert!(g.rects.iter().all(|r| approx(r.width, 390.0)));
    // The same spec on a wide viewport keeps the desktop rule.
    let wide = solve_balanced_grid(&spec, 4, Rect::new(0.0, 0.0, 1200.0, 600.0));
    assert_eq!(wide.placements.rows, vec![2, 2]);
}

#[test]
fn theme_specs_use_spacing_tokens_and_touch_minimums() {
    let theme = Theme::default_dark();
    let desktop = BalancedSpec::from_theme(&theme, false);
    let compact = BalancedSpec::from_theme(&theme, true);
    assert_eq!(desktop.gap, theme.spacing.s3);
    assert!(compact.gap >= theme.spacing.touch_gap);
    assert!(compact.min_cell.height >= theme.control_heights.touch);
    assert!(desktop.min_cell.width > 0.0 && desktop.min_cell.height > 0.0);
    assert_eq!(desktop.max_columns, BALANCED_MAX_COLUMNS);
}

#[test]
fn spatial_neighbors_follow_rows_and_nearest_centers() {
    let spec = BalancedSpec::new(0.0, Size::new(10.0, 10.0)).with_compact_below(0.0);
    // 5 items: [3, 2].
    let g = solve_balanced_grid(&spec, 5, Rect::new(0.0, 0.0, 600.0, 200.0));
    assert_eq!(g.neighbor(0, GridDirection::Right), Some(1));
    assert_eq!(g.neighbor(2, GridDirection::Right), None);
    assert_eq!(g.neighbor(0, GridDirection::Left), None);
    assert_eq!(
        g.neighbor(1, GridDirection::Down),
        Some(3),
        "tie picks the left cell"
    );
    assert_eq!(g.neighbor(2, GridDirection::Down), Some(4));
    assert_eq!(
        g.neighbor(4, GridDirection::Up),
        Some(2),
        "nearest center wins"
    );
    assert_eq!(g.neighbor(3, GridDirection::Down), None);
    assert_eq!(g.neighbor(9, GridDirection::Down), None);
}

// ---------------------------------------------------------------- widget fixtures

/// Records every event it receives and requests focus on press.
struct Probe {
    id: WidgetId,
    log: Rc<RefCell<Vec<String>>>,
    rect: Rect,
    handles_arrows: bool,
}

impl Probe {
    fn new(log: &Rc<RefCell<Vec<String>>>) -> Self {
        Self {
            id: WidgetId::next(),
            log: Rc::clone(log),
            rect: Rect::ZERO,
            handles_arrows: false,
        }
    }
}

impl Widget for Probe {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(40.0, 40.0))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.rect = r;
        LayoutNode::new(self.id, "Probe", WidgetRole::Surface, r)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let focused = c.is_focused(self.id);
        let tag = match e {
            Event::PointerDown { .. } => "down",
            Event::PointerUp { .. } => "up",
            Event::PointerMove(_) => "move",
            Event::KeyDown { .. } => "key",
            Event::TextInput(_) => "text",
            Event::Ime(_) => "ime",
            Event::Scroll { .. } => "scroll",
            Event::FocusLost => "blur",
            _ => return EventResponse::IGNORED,
        };
        self.log.borrow_mut().push(format!("{tag}:{focused}"));
        match e {
            Event::PointerDown { .. } => EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            },
            Event::KeyDown {
                key: Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown,
                ..
            } if self.handles_arrows && focused => EventResponse::HANDLED_REPAINT,
            Event::TextInput(_) | Event::Ime(_) if focused => EventResponse::HANDLED_REPAINT,
            _ => EventResponse::IGNORED,
        }
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        c.is_focused(self.id)
            .then(|| Rect::new(self.rect.x + 4.0, self.rect.y + 4.0, 1.0, 16.0))
    }
}

fn logs(n: usize) -> Vec<Rc<RefCell<Vec<String>>>> {
    (0..n).map(|_| Rc::new(RefCell::new(Vec::new()))).collect()
}

fn probe_grid(logs: &[Rc<RefCell<Vec<String>>>]) -> BalancedGrid {
    let mut grid = BalancedGrid::new().with_gap(12.0);
    for (i, log) in logs.iter().enumerate() {
        grid.insert(format!("k{i}"), Box::new(Probe::new(log)));
    }
    grid
}

fn host(grid: BalancedGrid, w: u32, h: u32) -> HeadlessHost<BalancedGrid> {
    let mut host =
        HeadlessHost::new(grid, Theme::default_dark(), w, h, 1.0, false).with_padding(Insets::ZERO);
    host.layout();
    host
}

fn down(p: Point) -> Event {
    Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn up(p: Point) -> Event {
    Event::PointerUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn key(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}

fn shift_tab() -> Event {
    Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    }
}

fn center(host: &HeadlessHost<BalancedGrid>, key: &str) -> Point {
    host.widget
        .cell_rect(key)
        .map(|r| r.center())
        .unwrap_or(Point::new(-1.0, -1.0))
}

// ---------------------------------------------------------------- widget behavior

#[test]
fn widget_lays_children_out_with_the_pure_geometry() {
    let l = logs(5);
    let mut h = host(probe_grid(&l), 912, 612);
    let spec = h.widget.resolved_spec(&h.context());
    let pad = BalancedGrid::content_padding(&h.context());
    assert_eq!(pad, h.theme.focus_width + h.theme.focus_offset);
    let inner = Rect::new(pad, pad, 912.0 - 2.0 * pad, 612.0 - 2.0 * pad);
    let g = solve_balanced_grid(&spec, 5, inner);
    for (i, rect) in g.rects.iter().enumerate() {
        assert_eq!(h.widget.cell_rect(&format!("k{i}")), Some(*rect));
    }
    assert_eq!(h.widget.key_at(g.rects[3].center()), Some("k3"));
    assert_eq!(
        h.widget.key_at(Point::new(g.rects[0].right() + 1.0, 10.0)),
        None
    );
    h.layout();
}

#[test]
fn identities_survive_reorder_resize_and_removal() {
    let l = logs(4);
    let mut h = host(probe_grid(&l), 800, 600);
    let ids: Vec<_> = (0..4)
        .map(|i| h.widget.child(&format!("k{i}")).map(|c| c.id()))
        .collect();
    h.dispatch(&down(center(&h, "k2")));
    h.dispatch(&up(center(&h, "k2")));
    assert_eq!(h.widget.focused_key(), Some("k2"));

    assert!(h.widget.reorder(&["k3", "k2", "k1", "k0"]));
    h.layout();
    assert_eq!(h.widget.keys(), vec!["k3", "k2", "k1", "k0"]);
    assert_eq!(h.widget.focused_key(), Some("k2"), "focus follows the key");
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(h.widget.child(&format!("k{i}")).map(|c| c.id()), *id);
    }
    // k2 now sits in slot 1 (top right of a 2x2 grid).
    let k2 = h.widget.cell_rect("k2").unwrap_or(Rect::ZERO);
    assert!(k2.x > 300.0 && k2.y < 100.0);

    // Typed text still reaches the same child after reorder + resize.
    h.width = 500;
    h.height = 900;
    h.layout();
    h.dispatch(&Event::TextInput("hi".into()));
    assert_eq!(l[2].borrow().last().map(String::as_str), Some("text:true"));

    // Removing the focused cell clears focus; others keep their identity.
    assert!(h.widget.remove("k2").is_some());
    h.layout();
    assert_eq!(h.widget.focused_key(), None);
    assert_eq!(h.widget.len(), 3);
    assert_eq!(h.widget.child("k0").map(|c| c.id()), ids[0]);
    // Inserting an existing key replaces the child in place without moving it.
    let old = h.widget.insert("k1", Box::new(Probe::new(&l[1])));
    assert!(old.is_some());
    assert_eq!(h.widget.keys(), vec!["k3", "k1", "k0"]);
}

#[test]
fn pointer_routes_to_the_hit_cell_and_captures_until_release() {
    let l = logs(2);
    let mut h = host(probe_grid(&l), 600, 400);
    let p = center(&h, "k0");
    let r = h.dispatch(&down(p));
    assert!(r.handled);
    assert_eq!(h.widget.focused_key(), Some("k0"));
    assert_eq!(h.widget.take_focus_changed().as_deref(), Some("k0"));
    assert_eq!(h.widget.take_focus_changed(), None);
    // Dragging over the neighbor keeps delivering to the captured child.
    let other = center(&h, "k1");
    h.dispatch(&Event::PointerMove(other));
    h.dispatch(&up(other));
    let log0 = l[0].borrow().clone();
    assert_eq!(
        log0.first().map(String::as_str),
        Some("down:true"),
        "focused before delivery"
    );
    assert!(log0.iter().any(|e| e.starts_with("up")), "{log0:?}");
    assert!(
        !l[1]
            .borrow()
            .iter()
            .any(|e| e.starts_with("down") || e.starts_with("up"))
    );
    // A press in the gap reaches nobody and clears cell focus.
    let gap = Point::new(
        h.widget.cell_rect("k0").map_or(0.0, |r| r.right()) + 1.0,
        p.y,
    );
    h.dispatch(&down(gap));
    h.dispatch(&up(gap));
    assert_eq!(h.widget.focused_key(), None);
    assert!(!l[1].borrow().iter().any(|e| e.starts_with("down")));
}

#[test]
fn hover_exit_is_delivered_to_the_previous_cell() {
    let l = logs(2);
    let mut h = host(probe_grid(&l), 600, 400);
    h.dispatch(&Event::PointerMove(center(&h, "k0")));
    h.dispatch(&Event::PointerMove(center(&h, "k1")));
    assert_eq!(
        l[0].borrow()
            .iter()
            .filter(|e| e.starts_with("move"))
            .count(),
        2
    );
}

#[test]
fn keyboard_tab_visits_every_cell_in_visual_order_then_leaves() {
    let l = logs(3);
    let mut h = host(probe_grid(&l), 900, 600);
    let mut seen = Vec::new();
    for _ in 0..3 {
        let r = h.dispatch(&key(Key::Tab));
        assert!(r.handled);
        seen.push(h.widget.focused_key().map(str::to_string));
    }
    assert_eq!(
        seen,
        vec![Some("k0".into()), Some("k1".into()), Some("k2".into())]
    );
    // Past the last cell the grid gives focus back to its parent.
    let r = h.dispatch(&key(Key::Tab));
    assert!(!r.handled);
    assert_eq!(h.widget.focused_key(), None);
    // Shift+Tab enters from the end.
    h.dispatch(&shift_tab());
    assert_eq!(h.widget.focused_key(), Some("k2"));
    h.dispatch(&shift_tab());
    assert_eq!(h.widget.focused_key(), Some("k1"));
}

#[test]
fn arrow_keys_move_between_cells_unless_the_child_consumes_them() {
    let l = logs(5);
    let mut grid = probe_grid(&l);
    let mut h = {
        grid.insert("k0", Box::new(Probe::new(&l[0])));
        host(grid, 900, 600)
    };
    h.dispatch(&key(Key::Tab));
    assert_eq!(h.widget.focused_key(), Some("k0"));
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.focused_key(), Some("k1"));
    h.dispatch(&key(Key::ArrowDown));
    assert_eq!(h.widget.focused_key(), Some("k3"));
    h.dispatch(&key(Key::ArrowUp));
    assert_eq!(
        h.widget.focused_key(),
        Some("k0"),
        "nearest center above, tie to the left"
    );
    // A child that consumes arrows (e.g. a terminal) keeps them.
    let mut consuming = Probe::new(&l[0]);
    consuming.handles_arrows = true;
    h.widget.insert("k0", Box::new(consuming));
    h.layout();
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.focused_key(), Some("k0"));
}

#[test]
fn ime_and_text_route_only_to_the_focused_cell() {
    let l = logs(3);
    let mut h = host(probe_grid(&l), 900, 600);
    assert!(h.widget.focus_key("k1"));
    h.focused = Some(h.widget.id());
    h.layout();
    h.dispatch(&Event::Ime(ImeEvent::Start));
    h.dispatch(&Event::TextInput("a".into()));
    assert_eq!(*l[1].borrow(), vec!["ime:true", "text:true"]);
    assert!(l[0].borrow().is_empty() && l[2].borrow().is_empty());
    let caret = h.widget.ime_cursor_rect(&h.context());
    let cell = h.widget.cell_rect("k1").unwrap_or(Rect::ZERO);
    assert_eq!(
        caret.map(|r| (r.x, r.y)),
        Some((cell.x + 4.0, cell.y + 4.0))
    );
    assert!(!h.widget.focus_key("missing"));
}

#[test]
fn overflowing_minimums_scroll_and_keyboard_focus_reveals_cells() {
    let l = logs(8);
    let grid = probe_grid(&l).with_min_cell_size(Size::new(300.0, 200.0));
    // 8 items: rows [4, 4] need 4*300 + 3*12 = 1236 wide (+ focus-ring padding).
    let mut h = host(grid, 1000, 500);
    assert!(!h.widget.scroll_state().can_scroll_y());
    assert!(h.widget.scroll_state().can_scroll_x());
    assert!(h.findings_ok());
    // Wheel scrolls the viewport; children move with it.
    let before = h.widget.cell_rect("k0").unwrap_or(Rect::ZERO);
    h.dispatch(&Event::Scroll {
        pos: Point::new(500.0, 250.0),
        delta_x: 120.0,
        delta_y: 0.0,
        modifiers: Modifiers::default(),
    });
    let after = h.widget.cell_rect("k0").unwrap_or(Rect::ZERO);
    assert!(approx(after.x, before.x - 120.0), "{before:?} -> {after:?}");
    // Keyboard focus to the last cell scrolls it fully into view.
    h.dispatch(&key(Key::Tab));
    for _ in 0..3 {
        h.dispatch(&key(Key::ArrowRight));
    }
    assert_eq!(h.widget.focused_key(), Some("k3"));
    let r = h.widget.cell_rect("k3").unwrap_or(Rect::ZERO);
    assert!(r.right() <= 1000.0 + 0.5 && r.x >= -0.5, "{r:?}");
    assert!(r.right() > 900.0, "scrolled only as far as needed: {r:?}");
}

trait Findings {
    fn findings_ok(&mut self) -> bool;
}
impl Findings for HeadlessHost<BalancedGrid> {
    fn findings_ok(&mut self) -> bool {
        let f = self.audit();
        if !f.is_empty() {
            eprintln!("{f:#?}");
        }
        f.is_empty()
    }
}

fn showcase(count: usize) -> BalancedGrid {
    let mut grid = BalancedGrid::new();
    for i in 0..count {
        let key = format!("tile-{i}");
        if i % 3 == 1 {
            grid.insert(
                key,
                Box::new(
                    TextBox::new()
                        .with_label(format!("Session {} message", i + 1))
                        .with_placeholder("Message"),
                ),
            );
        } else if i % 3 == 2 {
            grid.insert(key, Box::new(Button::new("Open")));
        } else {
            grid.insert(
                key,
                Box::new(Card::new().with_title("Session").with_subtitle("Idle")),
            );
        }
    }
    grid
}

#[test]
fn probes_pass_in_all_four_modes() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for (count, w, h) in [(1, 960, 640), (5, 960, 640), (12, 960, 640), (7, 390, 700)] {
                let mut host =
                    HeadlessHost::new(showcase(count), theme.clone(), w, h, 2.0, compact);
                let findings = host.audit();
                assert!(
                    findings.is_empty(),
                    "{:?} compact={compact} n={count} {w}x{h}: {findings:#?}",
                    theme.mode
                );
                // Focus a cell by keyboard and re-audit with rings painted.
                host.dispatch(&key(Key::Tab));
                assert!(host.audit().is_empty());
                let _ = host.render();
            }
        }
    }
}

#[test]
fn compact_mode_uses_touch_spacing() {
    let l = logs(2);
    let mut h = HeadlessHost::new(probe_grid(&l), Theme::default_light(), 900, 600, 1.0, true)
        .with_padding(Insets::ZERO);
    h.layout();
    let a = h.widget.cell_rect("k0").unwrap_or(Rect::ZERO);
    let b = h.widget.cell_rect("k1").unwrap_or(Rect::ZERO);
    assert!(b.x - a.right() + 0.01 >= h.theme.spacing.touch_gap);
}

#[test]
fn scrollbar_rails_never_cover_cells() {
    for compact in [false, true] {
        let l = logs(4);
        // 390 wide is a compact viewport: one column, four rows overflow vertically.
        let mut h = HeadlessHost::new(
            probe_grid(&l),
            Theme::default_dark(),
            390,
            400,
            1.0,
            compact,
        )
        .with_padding(Insets::ZERO);
        h.layout();
        assert!(h.widget.scroll_state().can_scroll_y());
        let rail = if compact {
            h.theme.control_heights.touch
        } else {
            h.theme.control_heights.xs
        };
        let bar = h.widget.geometry().rects[0];
        assert!(
            bar.right() <= 390.0 - rail + 0.01,
            "compact={compact} {bar:?}"
        );
        // A press just left of the rail still reaches the cell.
        let p = Point::new(bar.right() - 1.0, bar.center().y);
        h.dispatch(&down(p));
        assert_eq!(h.widget.focused_key(), Some("k0"));
    }
}
