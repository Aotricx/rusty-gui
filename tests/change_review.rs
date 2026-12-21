//! Accessible file review, reordering and touch layout regressions.
use rusty_gui::{platform::headless::HeadlessHost, *};

fn files() -> Vec<ReviewFile> {
    vec![
        ReviewFile::new(
            "src/ui/filter.rs",
            vec![
                ReviewLine::Context("fn visible() {".into()),
                ReviewLine::Removed("    hide();".into()),
                ReviewLine::Added("    filter_visible_items_before_updating_the_window();".into()),
                ReviewLine::Context("}".into()),
            ],
        )
        .with_start(7, 9)
        .with_expanded(true),
        ReviewFile::new(
            "src/widgets/nested/very-long-path/example.rs",
            vec![ReviewLine::Added("new".into())],
        ),
    ]
}

fn host() -> HeadlessHost<ChangeReview> {
    HeadlessHost::new(
        ChangeReview::new(files()),
        Theme::default_light(),
        390,
        600,
        2.,
        true,
    )
}

fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}

fn click(h: &mut HeadlessHost<ChangeReview>, down: Point, up: Point) {
    h.dispatch(&Event::PointerDown {
        pos: down,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.dispatch(&Event::PointerUp {
        pos: up,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
}

#[test]
fn keyboard_review_collapses_and_follows_paths_through_updates() {
    let mut h = host();
    let node = h.layout();
    let id = node.children[0].id;
    assert!(
        h.perform_accessibility_action(id, &AccessAction::Focus)
            .request_focus
    );
    h.dispatch(&key(Key::ArrowLeft));
    assert!(!h.widget.files()[0].is_expanded());
    assert_eq!(
        h.widget.take_event(),
        Some(ChangeReviewEvent::Expanded {
            path: "src/ui/filter.rs".into(),
            expanded: false
        })
    );
    h.dispatch(&key(Key::Enter));
    assert!(h.widget.files()[0].is_expanded());
    h.dispatch(&key(Key::Character(' ')));
    assert!(h.widget.files()[0].is_reviewed());
    assert!(!h.widget.files()[0].is_expanded());
    assert_eq!(h.widget.reviewed_count(), 1);
    let mut updated = files();
    updated.reverse();
    h.widget.set_files(updated);
    assert!(h.widget.files()[1].is_reviewed());
    h.dispatch(&key(Key::ArrowRight));
    assert!(h.widget.files()[1].is_expanded());
    h.dispatch(&key(Key::ArrowUp));
    h.dispatch(&key(Key::Character(' ')));
    assert_eq!(h.widget.reviewed_count(), 2);
    let mut changed = files();
    changed[0] = ReviewFile::new(
        "src/ui/filter.rs",
        vec![ReviewLine::Removed("obsolete".into())],
    );
    h.widget.set_files(changed);
    assert_eq!(h.widget.reviewed_count(), 1);
    assert!(h.widget.files()[0].is_expanded());
    assert!(!h.widget.files()[0].is_reviewed());
}

#[test]
fn pointer_cancellation_gaps_and_accessible_review() {
    let mut h = host();
    let n = h.layout();
    let a = n.children[0].bounds;
    let b = n.children[1].bounds;
    click(&mut h, a.center(), b.center());
    let gap = Point::new(a.right(), a.center().y);
    click(&mut h, gap, gap);
    assert_eq!(h.widget.take_event(), None);
    click(&mut h, b.center(), b.center());
    assert_eq!(
        h.widget.take_event(),
        Some(ChangeReviewEvent::Reviewed {
            path: "src/ui/filter.rs".into(),
            reviewed: true
        })
    );
    assert!(h.widget.take_event().is_none());
    h.layout();
    assert!(
        h.perform_accessibility_action(n.children[1].id, &AccessAction::Press)
            .handled
    );
    assert!(h.widget.files()[0].is_expanded());
    assert_eq!(h.widget.reviewed_count(), 0);
    h.widget.set_disabled(true);
    click(&mut h, b.center(), b.center());
    h.dispatch(&key(Key::Character(' ')));
    assert!(
        !h.perform_accessibility_action(n.children[1].id, &AccessAction::Press)
            .handled
    );
    assert_eq!(h.widget.reviewed_count(), 0);
    h.widget.set_files(vec![]);
    assert!(h.audit().is_empty());
}

#[test]
fn diff_wraps_and_disclosures_keep_separate_hit_targets() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for density in [Density::Compact, Density::Comfortable] {
            for compact in [false, true] {
                let theme = ThemeSelection {
                    mode,
                    density,
                    ..ThemeSelection::default()
                }
                .build_theme();
                let mut heights = vec![];
                for width in [260, 320, 390, 1050] {
                    let mut h = HeadlessHost::new(
                        ChangeReview::new(files()),
                        theme.clone(),
                        width,
                        1,
                        2.,
                        compact,
                    )
                    .with_padding(Insets::ZERO);
                    let size = h.widget.measure(
                        Constraints::loose(Size::new(width as f32, f32::INFINITY)),
                        &h.context(),
                    );
                    heights.push(size.height);
                    h.height = size.height.ceil() as u32;
                    let issues = h.audit();
                    assert!(issues.is_empty(), "{issues:?}");
                    let n = h.layout();
                    let a = n.children[0].bounds;
                    let b = n.children[1].bounds;
                    assert!(b.x - a.right() >= theme.spacing.touch_gap);
                    assert_eq!(h.widget.files()[0].counts(), (1, 1));
                    assert!(
                        n.children
                            .iter()
                            .any(|line| line.label.contains("filter_visible_items_before"))
                    );
                    let next = n
                        .children
                        .iter()
                        .find(|child| child.label.starts_with("src/widgets"))
                        .unwrap();
                    assert!(next.bounds.y - b.bottom() >= theme.spacing.touch_gap);
                    click(&mut h, next.bounds.center(), next.bounds.center());
                    assert!(h.widget.files()[1].is_expanded());
                }
                assert!(heights[0] > heights[3]);
            }
        }
    }
}

#[test]
fn compact_indent_stays_with_code_and_standalone_accepts_tab() {
    let mut h = host();
    h.width = 260;
    h.widget = h.widget.with_tab_entry(true);
    let layout = h.layout();
    let code = layout
        .children
        .iter()
        .find(|line| line.label.contains("filter_visible_items_before"))
        .unwrap();
    let s = h.theme.spacing;
    let width = code.bounds.width - s.s8 - s.s5 - s.s2;
    let wrapped = text::TextLayout::layout(
        "    filter_visible_items_before_updating_the_window();",
        h.theme.type_scale.copy,
        FontWeight::Regular,
        text::WrapMode::Glyph,
        Some(width),
    );
    assert_eq!(code.bounds.height, wrapped.size.height + 2. * s.s1);
    assert!(h.dispatch(&key(Key::Tab)).request_focus);
    h.dispatch(&key(Key::End));
    h.dispatch(&key(Key::Enter));
    assert!(h.widget.files()[1].is_expanded());
}

#[test]
fn a_large_diff_shares_line_nodes_and_keeps_its_height() {
    let lines = (0..5000)
        .map(|i| ReviewLine::Added(format!("line {i}")))
        .collect();
    let mut h = host();
    h.widget
        .set_files(vec![ReviewFile::new("big.rs", lines).with_expanded(true)]);
    let size = h.widget.measure(
        Constraints::loose(Size::new(390., f32::INFINITY)),
        &h.context(),
    );
    let node = h.layout();
    assert!(node.children.len() <= 502, "{}", node.children.len());
    assert!(node.children.iter().any(|n| n.label.contains("line 4999")));
    h.widget
        .set_files(vec![ReviewFile::new("big.rs", vec![]).with_expanded(true)]);
    let empty = h.widget.measure(
        Constraints::loose(Size::new(390., f32::INFINITY)),
        &h.context(),
    );
    assert!(
        size.height > empty.height,
        "a changed diff is wrapped again"
    );
}
