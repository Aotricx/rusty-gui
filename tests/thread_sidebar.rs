//! Project-thread disclosure, input and accessibility regressions.
use rusty_gui::*;

fn sample() -> ThreadSidebar {
    ThreadSidebar::new(vec![
        ThreadGroup::new(
            "docs",
            "Documentation",
            vec![
                ThreadEntry::new("links", "Fix links", ActivityState::Working),
                ThreadEntry::new(
                    "mobile",
                    "Validate mobile headers".repeat(8),
                    ActivityState::NeedsInput,
                )
                .with_files(5)
                .with_unread(true),
            ],
        ),
        ThreadGroup::new(
            "site",
            "Website",
            vec![ThreadEntry::new("copy", "Improve copy", ActivityState::Done).with_unread(true)],
        ),
    ])
}
fn cases(mut run: impl FnMut(&mut ThreadSidebar, &UiContext<'_>, f32)) {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for density in [Density::Comfortable, Density::Compact] {
            let theme = ThemeSelection {
                mode,
                density,
                corners: CornerStyle::Circle,
                ..Default::default()
            }
            .build_theme();
            for compact in [false, true] {
                for width in [260., 320., 390., 1050.] {
                    let mut view = sample();
                    let ctx = UiContext {
                        theme: &theme,
                        compact,
                        focused: Some(view.id()),
                        focus_visible: true,
                        scale_factor: 2.,
                    };
                    run(&mut view, &ctx, width);
                }
            }
        }
    }
}
fn layout(w: &mut ThreadSidebar, c: &UiContext<'_>, width: f32) -> LayoutNode {
    let size = w.measure(Constraints::loose(Size::new(width, f32::INFINITY)), c);
    let bounds = Rect::new(0., 0., width, size.height);
    let root = w.layout(bounds, c);
    let issues = audit_tree(&root, bounds, c.compact);
    assert!(issues.is_empty(), "{issues:?}");
    for pair in root.children.windows(2) {
        assert!(
            pair[1].bounds.y - pair[0].bounds.bottom()
                >= if c.compact {
                    c.theme.spacing.touch_gap
                } else {
                    c.theme.spacing.s1
                }
        );
    }
    root
}
fn key(w: &mut ThreadSidebar, c: &UiContext<'_>, key: Key) {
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
fn pointer(w: &mut ThreadSidebar, c: &UiContext<'_>, start: Point, end: Point) -> bool {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let down = w.handle_event(
        &Event::PointerDown {
            pos: start,
            button,
            modifiers,
        },
        c,
    );
    let up = w.handle_event(
        &Event::PointerUp {
            pos: end,
            button,
            modifiers,
        },
        c,
    );
    if down.handled {
        assert!(down.request_focus && down.needs_repaint && up.handled);
    }
    down.handled
}
#[test]
fn open_marks_read_and_does_not_trigger_from_gaps_or_drag_off() {
    cases(|w, c, width| {
        let root = layout(w, c, width);
        assert_eq!(root.children.len(), 5);
        let item = &root.children[2];
        assert!(
            item.label.contains("Unread")
                && item.label.contains("5 files")
                && item.label.contains(&"Validate mobile headers".repeat(8))
        );
        let pos = item.bounds.center();
        let edge = Point::new(pos.x, item.bounds.bottom());
        assert!(!pointer(w, c, edge, edge));
        assert!(pointer(w, c, pos, edge));
        assert_eq!(w.take_opened(), None);
        assert!(pointer(w, c, pos, pos));
        assert_eq!(w.selected(), Some("mobile"));
        assert_eq!(w.take_opened().as_deref(), Some("mobile"));
        assert_eq!(w.take_opened(), None);
        assert!(!layout(w, c, width).children[2].label.contains("Unread"));
        let group = root.children[0].bounds.center();
        assert!(pointer(w, c, group, group));
        assert_eq!(w.take_toggled(), Some(("docs".into(), false)));
        let folded = layout(w, c, width);
        assert_eq!(folded.children.len(), 4);
        assert_eq!(folded.children[1].id, item.id);
        assert_eq!(folded.children[2].id, root.children[3].id);
    });
}
#[test]
fn roving_focus_keeps_active_thread_in_folded_group_until_switch() {
    cases(|w, c, width| {
        layout(w, c, width);
        key(w, c, Key::ArrowRight);
        assert_eq!(w.selected(), None);
        key(w, c, Key::Enter);
        assert_eq!(w.take_opened().as_deref(), Some("links"));
        key(w, c, Key::ArrowLeft);
        key(w, c, Key::ArrowLeft);
        let closed = layout(w, c, width);
        assert!(closed.children[0].label.contains("Needs input"));
        key(w, c, Key::End);
        key(w, c, Key::Character(' '));
        assert_eq!(w.take_opened().as_deref(), Some("copy"));
        assert_eq!(layout(w, c, width).children.len(), 3);
        key(w, c, Key::Enter);
        assert_eq!(w.take_opened().as_deref(), Some("copy"));
        key(w, c, Key::Home);
        key(w, c, Key::ArrowRight);
        key(w, c, Key::ArrowDown);
        key(w, c, Key::Enter);
        assert_eq!(w.take_opened().as_deref(), Some("links"));
    });
}
#[test]
fn accessible_actions_respect_disabled_state_and_reveal_end() {
    cases(|w, c, width| {
        let tree = layout(w, c, width);
        let last = tree.children[4].id;
        let r = Rect::new(0., 0., width, tree.bounds.height / 2.);
        w.layout(r, c);
        key(w, c, Key::End);
        let visible = w.layout(r, c);
        assert!(
            visible
                .children
                .iter()
                .any(|n| n.id == last && n.bounds.bottom() <= r.bottom())
        );
        assert!(
            w.handle_accessibility_action(last, &AccessAction::Press, c)
                .handled
        );
        assert_eq!(w.take_opened().as_deref(), Some("copy"));
        w.set_disabled(true);
        assert!(
            !w.handle_accessibility_action(last, &AccessAction::Press, c)
                .handled
        );
        let p = visible.children.last().unwrap().bounds.center();
        assert!(!pointer(w, c, p, p));
        assert_eq!(w.take_opened(), None);
    });
}

#[test]
fn status_refresh_keeps_selection_without_faking_user_actions() {
    cases(|w, c, width| {
        assert!(w.select("links"));
        assert!(!w.select("missing"));
        assert!(
            w.update(
                ThreadEntry::new("links", "Resolve redirects", ActivityState::Done)
                    .with_files(1)
                    .with_unread(true)
            )
        );
        let tree = layout(w, c, width);
        assert_eq!(
            tree.children[1].label,
            "Documentation, Resolve redirects, Done, 1 file changed"
        );
        assert_eq!(w.selected(), Some("links"));
        assert_eq!(w.take_opened(), None);
        let group = tree.children[0].id;
        assert!(
            w.handle_accessibility_action(group, &AccessAction::Collapse, c)
                .handled
        );
        assert_eq!(w.take_toggled(), Some(("docs".into(), false)));
        assert!(
            w.handle_accessibility_action(group, &AccessAction::Expand, c)
                .handled
        );
        assert_eq!(w.take_toggled(), Some(("docs".into(), true)));
        let mut empty = ThreadSidebar::new(vec![]);
        assert!(layout(&mut empty, c, width).children.is_empty());
    });
}

#[test]
fn focus_loss_cancels_press_and_wheel_chains_at_the_edge() {
    cases(|w, c, width| {
        let full = layout(w, c, width);
        let bounds = Rect::new(0., 0., width, full.bounds.height * 0.5);
        let first = w.layout(bounds, c);
        let pos = first.children[1].bounds.center();
        let modifiers = Modifiers::default();
        let button = MouseButton::Left;
        w.handle_event(
            &Event::PointerDown {
                pos,
                button,
                modifiers,
            },
            c,
        );
        w.handle_event(&Event::FocusLost, c);
        w.handle_event(
            &Event::PointerUp {
                pos,
                button,
                modifiers,
            },
            c,
        );
        assert_eq!(w.take_opened(), None);
        let scroll = |delta_y| Event::Scroll {
            pos,
            delta_x: 0.,
            delta_y,
            modifiers,
        };
        assert!(w.handle_event(&scroll(bounds.height / 2.), c).handled);
        let mid = w.layout(bounds, c);
        assert!(
            mid.children[0].bounds.y < first.children[0].bounds.y
                || mid.children[0].id != first.children[0].id
        );
        assert!(w.handle_event(&scroll(full.bounds.height), c).handled);
        assert!(!w.handle_event(&scroll(1.), c).handled);
        let end = w.layout(bounds, c);
        assert_eq!(
            end.children.last().unwrap().id,
            full.children.last().unwrap().id
        );
        assert!(audit_tree(&end, bounds, c.compact).is_empty());
        key(w, c, Key::Home);
        assert_eq!(
            w.layout(bounds, c).children[0].bounds,
            first.children[0].bounds
        );
    });
}
