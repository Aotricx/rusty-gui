//! Explorer folders distinguish opening content from disclosure.
use rusty_gui::*;

fn sample() -> FileTree {
    let deep = FileNode::file("Scene data from the northernmost peninsula.csv")
        .with_change(FileChange::Modified);
    FileTree::new(vec![
        FileNode::folder(
            "Projects",
            vec![
                FileNode::folder(
                    "Atlas",
                    vec![
                        FileNode::file("Overview.md"),
                        FileNode::folder("Reports", vec![FileNode::folder("Results", vec![deep])]),
                    ],
                ),
                FileNode::folder("Studio", vec![FileNode::file("Intro.mov")]),
            ],
        ),
        FileNode::lazy_folder("Downloads"),
        FileNode::file("Launch.pdf"),
    ])
    .with_explorer_style(true)
}
fn cases(mut run: impl FnMut(&mut FileTree, &UiContext<'_>, Rect)) {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for density in [Density::Comfortable, Density::Compact] {
            let t = ThemeSelection {
                mode,
                density,
                corners: CornerStyle::Circle,
                ..Default::default()
            }
            .build_theme();
            for compact in [false, true] {
                for width in [208., 260., 320., 350., 390.] {
                    let mut tree = sample();
                    let ctx = UiContext {
                        theme: &t,
                        focused: Some(tree.id()),
                        focus_visible: true,
                        scale_factor: 2.,
                        compact,
                    };
                    let r = Rect::new(0., 0., width, 640.);
                    run(&mut tree, &ctx, r);
                }
            }
        }
    }
}
fn key(w: &mut FileTree, c: &UiContext<'_>, key: Key) {
    assert!(
        w.handle_event(
            &Event::KeyDown {
                keypad: false,
                key,
                modifiers: Modifiers::default()
            },
            c
        )
        .handled
    );
}
fn click(w: &mut FileTree, c: &UiContext<'_>, start: Point, end: Point) -> bool {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let down = w.handle_event(
        &Event::PointerDown {
            button,
            pos: start,
            modifiers,
        },
        c,
    );
    w.handle_event(
        &Event::PointerUp {
            button,
            pos: end,
            modifiers,
        },
        c,
    );
    if down.handled {
        assert!(down.needs_repaint && down.request_focus)
    }
    down.handled
}
#[test]
fn select_collapsed_descendant_expands_and_reveals_but_never_opens() {
    cases(|w, c, r| {
        let path = "Projects/Atlas/Reports/Results/Scene data from the northernmost peninsula.csv";
        assert!(w.select_path(path));
        assert!(!w.select_path("Projects/Studio/unknown"));
        assert!(!w.is_expanded("Projects/Studio"));
        assert_eq!(w.selected_path().as_deref(), Some(path));
        assert_eq!(w.take_opened(), None);
        let small = Rect::new(0., 0., r.width, c.control_height() * 3.);
        let tree = w.layout(small, c);
        let selected = tree
            .children
            .iter()
            .find(|n| n.label.starts_with("Scene data"))
            .unwrap();
        assert!(selected.bounds.bottom() <= small.bottom() && selected.bounds.y >= small.y);
        assert!(audit_tree(&tree, small, c.compact).is_empty());
        let tree = w.layout(r, c);
        let issues = audit_tree(&tree, r, c.compact);
        assert!(issues.is_empty(), "{issues:?}");
        for pair in tree.children.windows(2) {
            let gap = if c.compact {
                c.theme.spacing.touch_gap
            } else {
                c.theme.spacing.s1
            };
            assert!(pair[1].bounds.y - pair[0].bounds.bottom() >= gap);
        }
        key(w, c, Key::Enter);
        assert_eq!(w.take_opened().as_deref(), Some(path));
        assert_eq!(w.take_activated().as_deref(), Some(path));
        key(w, c, Key::ArrowLeft);
        key(w, c, Key::Enter);
        assert_eq!(
            w.take_opened().as_deref(),
            Some("Projects/Atlas/Reports/Results")
        );
        assert!(w.is_expanded("Projects/Atlas/Reports/Results"));
    });
}
#[test]
fn disclosure_preserves_other_selection_and_never_opens() {
    cases(|w, c, r| {
        w.select_path("Launch.pdf");
        let tree = w.layout(r, c);
        let row = tree.children[0].bounds;
        let arrow = Point::new(row.x + c.theme.spacing.s4, row.center().y);
        assert!(click(w, c, arrow, arrow));
        assert!(w.is_expanded("Projects"));
        assert_eq!(w.selected_path().as_deref(), Some("Launch.pdf"));
        assert_eq!(w.take_opened(), None);
        let gap = Point::new(row.center().x, row.bottom());
        assert!(!click(w, c, gap, gap));
        assert!(click(w, c, row.center(), gap));
        assert_eq!(w.take_opened(), None);
        assert!(click(w, c, row.center(), row.center()));
        assert_eq!(w.take_opened().as_deref(), Some("Projects"));
        assert!(w.is_expanded("Projects"));
        assert!(click(w, c, arrow, arrow));
        assert!(!w.is_expanded("Projects"));
        assert_eq!(w.take_opened(), None);
    });
}
#[test]
fn accessible_press_is_navigation_expand_is_disclosure() {
    cases(|w, c, r| {
        let root = w.layout(r, c);
        let dir = root.children[1].id;
        assert!(
            w.handle_accessibility_action(dir, &AccessAction::Press, c)
                .handled
        );
        assert_eq!(w.take_opened().as_deref(), Some("Downloads"));
        assert_eq!(w.take_load_requested().as_deref(), Some("Downloads"));
        assert!(!w.is_expanded("Downloads"));
        w.set_children("Downloads", vec![FileNode::file("Sky.png")]);
        assert!(
            w.handle_accessibility_action(dir, &AccessAction::Expand, c)
                .handled
        );
        assert_eq!(w.take_opened(), None);
        key(w, c, Key::ArrowRight);
        key(w, c, Key::Enter);
        assert_eq!(w.take_opened().as_deref(), Some("Downloads/Sky.png"));
    });
}

#[test]
fn touch_gap_does_not_open_or_disclose() {
    cases(|w, c, r| {
        if !c.compact {
            return;
        }
        let row = w.layout(r, c).children[0].bounds;
        let x = row.x + c.theme.spacing.s1 + c.theme.control_heights.touch;
        for offset in [0., c.theme.spacing.touch_gap * 0.5] {
            let p = Point::new(x + offset, row.center().y);
            assert!(!click(w, c, p, p));
        }
        let arrow = Point::new(x - c.theme.spacing.s1, row.center().y);
        assert!(click(w, c, arrow, row.center()));
        assert!(click(w, c, row.center(), arrow));
        assert!(!w.is_expanded("Projects"));
        assert_eq!(w.take_opened(), None);
    });
}
