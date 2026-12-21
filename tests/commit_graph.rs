//! Commit graph: lane assignment, selection, keyboard, virtualisation, audits.
use rusty_gui::graph::{Commit, Half, LaneBuilder, Segment, layout_commits};
use rusty_gui::input::CursorIcon;
use rusty_gui::*;

fn seg(from: usize, to: usize, half: Half) -> (usize, usize, Half) {
    (from, to, half)
}
fn shape(s: &[Segment]) -> Vec<(usize, usize, Half)> {
    s.iter().map(|s| seg(s.from, s.to, s.half)).collect()
}

fn diamond() -> Vec<Commit> {
    vec![
        Commit::new("m", &["a", "b"], "Merge branch"),
        Commit::new("a", &["r"], "feat(ui): left"),
        Commit::new("b", &["r"], "fix: right"),
        Commit::new("r", &[], "root"),
    ]
}

#[test]
fn merge_diamond_lanes() {
    let rows = layout_commits(&diamond());
    assert_eq!(rows[0].lane, 0);
    assert_eq!(
        shape(&rows[0].segments),
        [seg(0, 0, Half::Bottom), seg(0, 1, Half::Bottom)]
    );
    assert_eq!(rows[1].lane, 0);
    assert_eq!(
        shape(&rows[1].segments),
        [
            seg(0, 0, Half::Top),
            seg(1, 1, Half::Full),
            seg(0, 0, Half::Bottom)
        ]
    );
    assert_eq!(rows[2].lane, 1);
    assert_eq!(
        shape(&rows[2].segments),
        [
            seg(0, 0, Half::Full),
            seg(1, 1, Half::Top),
            seg(1, 0, Half::Bottom)
        ]
    );
    assert_eq!(rows[3].lane, 0);
    assert_eq!(shape(&rows[3].segments), [seg(0, 0, Half::Top)]);
    assert!(rows.iter().all(|r| r.width > r.lane));
    assert_eq!(rows[0].width, 2);
    // The branch keeps one colour from fork to join.
    assert_eq!(rows[0].segments[1].color, rows[2].segments[1].color);
    assert_ne!(rows[0].segments[0].color, rows[0].segments[1].color);
}

#[test]
fn linear_history_stays_in_lane_zero() {
    let list: Vec<Commit> = (0..50)
        .map(|i| Commit::new(format!("c{i}"), &[&format!("c{}", i + 1)], "x"))
        .collect();
    assert!(
        layout_commits(&list)
            .iter()
            .all(|r| r.lane == 0 && r.width == 1)
    );
}

#[test]
fn free_lanes_are_reused_and_chunks_match_one_shot() {
    let mut list = diamond();
    list.push(Commit::new("x", &["y"], "later tip"));
    list.push(Commit::new("y", &[], "end"));
    let whole = layout_commits(&list);
    assert_eq!(
        whole[4].lane, 0,
        "lane 1 freed by the merge is reused or lane 0 is free"
    );
    let mut b = LaneBuilder::new();
    let chunked: Vec<_> = list.iter().map(|c| b.push(c)).collect();
    assert_eq!(whole, chunked);
}

#[test]
fn conventional_kind_and_short_id() {
    let k = |s: &str| {
        Commit::new("0123456789abcdef", &[], s)
            .kind()
            .map(str::to_owned)
    };
    assert_eq!(k("feat: add"), Some("feat".into()));
    assert_eq!(k("fix(core)!: hard"), Some("fix".into()));
    assert_eq!(k("Update docs: now"), None);
    assert_eq!(k("no colon here"), None);
    assert_eq!(
        Commit::new("0123456789abcdef", &[], "x").short_id(),
        "0123456"
    );
    assert!(Commit::new("m", &["a", "b"], "x").is_merge());
}

const R: Rect = Rect {
    x: 8.,
    y: 8.,
    width: 640.,
    height: 360.,
};
fn ctx(theme: &Theme, id: Option<WidgetId>, compact: bool) -> UiContext<'_> {
    UiContext {
        theme,
        compact,
        scale_factor: 2.,
        focused: id,
        focus_visible: true,
    }
}
fn key(k: Key, shift: bool) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers {
            shift,
            ..Modifiers::default()
        },
    }
}
fn click(p: Point, m: Modifiers) -> Event {
    Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: m,
    }
}
fn primary() -> Modifiers {
    Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    }
}
fn many(n: usize) -> Vec<Commit> {
    (0..n)
        .map(|i| {
            let mut c = Commit::new(
                format!("{i:040x}"),
                &[&format!("{:040x}", i + 1)],
                format!("fix: change number {i}"),
            );
            c.author = "Dev".into();
            c.when = "2h ago".into();
            c.additions = Some(3);
            c.deletions = Some(1);
            c
        })
        .collect()
}
/// Centre of visible row `i` for the current scroll offset.
fn row_pt(g: &CommitGraph, row_h: f32, i: usize) -> Point {
    Point::new(
        R.x + 300.,
        R.y + 2. + (i as f32 + 0.5) * row_h - g.scroll_offset().y,
    )
}

#[test]
fn four_mode_audit() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for filter in ["", "left"] {
                let mut list = diamond();
                list[1].tags = vec!["v1.0".into()];
                list[2].automated = true;
                let mut g = CommitGraph::new(list).with_has_more(true);
                g.set_filter(filter);
                let c = ctx(&theme, Some(g.id()), compact);
                let n = g.layout(R, &c);
                assert!(
                    audit_tree(&n, R, compact).is_empty(),
                    "{:?}",
                    audit_tree(&n, R, compact)
                );
                let mut px = Pixmap::new(660, 380, 2.);
                g.paint(&mut px.canvas(), &c);
            }
        }
    }
}

#[test]
fn pointer_selection_single_range_toggle() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(many(30));
    let c = ctx(&theme, None, false);
    g.layout(R, &c);
    // Derive the row height from where the second row begins.
    let rh = row_height(&g, &c, 30);
    let r = g.handle_event(&click(row_pt(&g, rh, 0), Modifiers::default()), &c);
    assert!(r.request_focus);
    assert_eq!(g.selected_ids().len(), 1);
    assert!(g.take_selection_changed());
    g.handle_event(
        &click(
            row_pt(&g, rh, 3),
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        ),
        &c,
    );
    assert_eq!(g.selected_ids().len(), 4);
    g.handle_event(&click(row_pt(&g, rh, 5), primary()), &c);
    assert_eq!(g.selected_ids().len(), 5);
    g.handle_event(&click(row_pt(&g, rh, 1), primary()), &c);
    assert_eq!(g.selected_ids().len(), 4);
    g.handle_event(
        &Event::MultiClick {
            pos: row_pt(&g, rh, 5),
            button: MouseButton::Left,
            count: 2,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert_eq!(
        g.take_activated().as_deref(),
        Some(g.commits()[5].id.as_str())
    );
    assert!(g.take_activated().is_none());
}

/// Row height, from the unconstrained measure of a list of `rows` rows.
fn row_height(g: &CommitGraph, c: &UiContext<'_>, rows: usize) -> f32 {
    g.measure(Constraints::loose(Size::new(640., f32::INFINITY)), c)
        .height
        / rows as f32
}

#[test]
fn keyboard_navigation_selection_and_activation() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(many(100)).with_has_more(true);
    let c = ctx(&theme, Some(g.id()), false);
    g.layout(R, &c);
    g.handle_event(&key(Key::ArrowDown, false), &c);
    assert_eq!(g.active_id(), Some(g.commits()[0].id.as_str()));
    g.handle_event(&key(Key::ArrowDown, false), &c);
    g.handle_event(&key(Key::ArrowDown, true), &c);
    assert_eq!(g.selected_ids().len(), 2);
    g.handle_event(&key(Key::ArrowUp, false), &c);
    assert_eq!(g.selected_ids().len(), 1);
    g.handle_event(&key(Key::End, false), &c);
    assert!(g.scroll_offset().y > 0.);
    assert!(g.active_id().is_none(), "footer row has no commit");
    g.handle_event(&key(Key::Enter, false), &c);
    assert!(g.take_load_more());
    assert!(!g.take_load_more());
    g.handle_event(&key(Key::Home, false), &c);
    assert_eq!(g.scroll_offset().y, 0.);
    g.handle_event(&key(Key::PageDown, false), &c);
    let id = g.active_id().map(str::to_owned).expect("active");
    g.handle_event(&key(Key::Enter, false), &c);
    assert_eq!(g.take_activated(), Some(id));
    g.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::Character('a'),
            modifiers: primary(),
        },
        &c,
    );
    assert_eq!(g.selected_ids().len(), 100);
    g.handle_event(&key(Key::Escape, false), &c);
    assert_eq!(g.selected_ids().len(), 1);
    // Unfocused graphs ignore keys.
    let idle = ctx(&theme, None, false);
    assert!(!g.handle_event(&key(Key::ArrowDown, false), &idle).handled);
}

#[test]
fn load_more_row_click_and_append() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(many(2)).with_has_more(true);
    let c = ctx(&theme, None, false);
    g.layout(R, &c);
    let rh = row_height(&g, &c, 3);
    g.handle_event(
        &click(
            Point::new(R.x + 300., R.y + 2. + rh * 2.5),
            Modifiers::default(),
        ),
        &c,
    );
    assert!(g.take_load_more());
    g.append(many(5)[2..].to_vec());
    g.set_has_more(false);
    assert_eq!(g.visible_len(), 5);
}

#[test]
fn filter_hides_rails_and_selection_survives() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(diamond());
    let c = ctx(&theme, None, false);
    g.layout(R, &c);
    assert!(g.select("b"));
    g.set_filter("LEFT");
    assert_eq!(g.visible_len(), 1);
    assert_eq!(g.selected_ids(), ["b"]);
    assert!(!g.select("b"), "filtered rows cannot be picked");
    g.set_filter("");
    assert_eq!(g.visible_len(), 4);
}

#[test]
fn hundred_thousand_commits_paint_a_window() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(many(100_000));
    let c = ctx(&theme, Some(g.id()), false);
    g.layout(R, &c);
    let mut px = Pixmap::new(660, 380, 1.);
    g.paint(&mut px.canvas(), &c);
    assert!(g.painted_rows() <= 12, "{}", g.painted_rows());
    g.handle_event(&key(Key::ArrowDown, false), &c);
    g.handle_event(&key(Key::End, false), &c);
    g.layout(R, &c);
    g.paint(&mut px.canvas(), &c);
    assert!(g.painted_rows() <= 12);
    assert!(g.scroll_offset().y > 1.0e6);
    assert!(!g.wants_tick(), "static lists never tick");
}

#[test]
fn wheel_scrolls_and_pointer_moves_report_cursor() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(many(200));
    let c = ctx(&theme, None, false);
    g.layout(R, &c);
    let r = g.handle_event(&Event::PointerMove(Point::new(R.x + 100., R.y + 20.)), &c);
    assert_eq!(r.cursor, Some(CursorIcon::Pointer));
    let r = g.handle_event(&Event::PointerMove(Point::new(R.x - 4., R.y + 20.)), &c);
    assert!(r.cursor.is_none());
    g.handle_event(
        &Event::Scroll {
            pos: Point::new(R.x + 100., R.y + 20.),
            delta_x: 0.,
            delta_y: 500.,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert!(g.scroll_offset().y > 0.);
}

#[test]
fn activation_keeps_the_commit_when_history_is_replaced() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(many(100));
    let c = ctx(&theme, Some(g.id()), false);
    g.layout(R, &c);
    g.handle_event(&key(Key::End, false), &c);
    g.handle_event(&key(Key::Enter, false), &c);
    let id = g.commits()[99].id.clone();
    g.set_commits(many(3));
    assert_eq!(g.take_activated(), Some(id));
}

#[test]
fn filtering_keeps_the_cursor_on_its_commit() {
    let theme = Theme::default_dark();
    let mut g = CommitGraph::new(diamond());
    let c = ctx(&theme, Some(g.id()), false);
    g.layout(R, &c);
    assert!(g.select("b"));
    g.set_filter("right");
    assert_eq!(g.active_id(), Some("b"));
    g.set_filter("");
    assert_eq!(g.active_id(), Some("b"));
    g.set_filter("left");
    assert_eq!(g.active_id(), None);
}

#[test]
fn visible_rows_are_exposed_and_can_be_picked() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut g = CommitGraph::new(diamond());
            let c = ctx(&theme, None, compact);
            let n = g.layout(R, &c);
            assert!(
                audit_tree(&n, R, compact).is_empty(),
                "{:?}",
                audit_tree(&n, R, compact)
            );
            let row = &n.children[1];
            let semantics = row.semantics.as_ref().expect("row semantics");
            assert!(
                semantics
                    .name
                    .as_deref()
                    .is_some_and(|s| s.contains("left"))
            );
            g.handle_accessibility_action(row.id, &AccessAction::Press, &c);
            assert_eq!(g.selected_ids(), ["a"]);
        }
    }
}

#[test]
fn parents_that_never_arrive_do_not_grow_rows_forever() {
    let commits: Vec<Commit> = (0..10_000)
        .map(|i| {
            Commit::new(
                format!("c{i}"),
                &[&format!("gone{i}"), &format!("also{i}")],
                "x",
            )
        })
        .collect();
    let rows = layout_commits(&commits);
    assert!(rows.iter().all(|r| r.width <= 32 && r.segments.len() <= 66));
}
