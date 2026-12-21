//! Behavioral coverage for the same widget embedded in the portable and desktop gallery.
use AgentRunsVariant as V;
use rusty_gui::*;
fn mount(variant: V) -> AgentRuns {
    let d = AgentRunsDemo::default();
    let mut w = AgentRuns::new(d.runs().to_vec());
    w.set_variant(variant);
    w
}
fn layout(w: &mut AgentRuns, width: f32, c: &UiContext<'_>) -> LayoutNode {
    let size = w.measure(Constraints::loose(Size::new(width, f32::INFINITY)), c);
    let r = Rect::new(0., 0., width, size.height);
    let root = w.layout(r, c);
    let findings = audit_tree(&root, r, c.compact);
    assert!(findings.is_empty(), "{:?} {findings:?}", w.variant());
    for (i, a) in root.children.iter().enumerate() {
        for b in &root.children[i + 1..] {
            assert!(
                a.bounds.intersection(&b.bounds).is_none(),
                "{:?}: {} {:?} overlaps {} {:?}",
                w.variant(),
                a.label,
                a.bounds,
                b.label,
                b.bounds
            );
        }
    }
    root
}
fn press(w: &mut AgentRuns, name: &str, c: &UiContext<'_>) {
    let node = layout(w, 320., c);
    let pos = node
        .children
        .iter()
        .find(|n| n.label == name)
        .unwrap_or_else(|| {
            panic!(
                "Missing {name} {:?}",
                node.children.iter().map(|n| &n.label).collect::<Vec<_>>()
            )
        })
        .bounds
        .center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    assert!(
        w.handle_event(
            &Event::PointerDown {
                pos,
                button,
                modifiers
            },
            c
        )
        .needs_repaint
    );
    w.handle_event(
        &Event::PointerUp {
            pos,
            button,
            modifiers,
        },
        c,
    );
}
fn key(w: &mut AgentRuns, k: Key, c: &UiContext<'_>) {
    assert!(
        w.handle_event(
            &Event::KeyDown {
                keypad: false,
                key: k,
                modifiers: Modifiers::default()
            },
            c
        )
        .handled
    );
}
fn cases(mut f: impl FnMut(&UiContext<'_>)) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            f(&UiContext {
                theme: &theme,
                compact,
                focused: None,
                focus_visible: true,
                scale_factor: 2.,
            });
        }
    }
}
#[test]
fn variants_fit_at_phone_width_and_expose_content() {
    cases(|c| {
        for v in V::ALL {
            let mut w = mount(v);
            let mut rows = w.runs().to_vec();
            rows[0].name = "Expedition coast survey ".repeat(6);
            rows[0].reasoning = "Plan for extensive site survey. ".repeat(16);
            w.set_runs(rows);
            for width in [248., 320., 600.] {
                let tree = layout(&mut w, width, c);
                assert!(!tree.children.is_empty());
                let mut pix = Pixmap::new(width as u32, tree.bounds.height.ceil() as u32, 2.);
                w.paint(&mut pix.canvas(), c);
            }
            w.set_runs(vec![]);
            layout(&mut w, 320., c);
        }
    })
}
#[test]
fn keyboard_disclosure_and_detail_survive_incremental_reorder() {
    cases(|ctx| {
        for v in [V::Expand, V::Details] {
            let mut w = mount(v);
            let c = &UiContext {
                focused: Some(w.id()),
                ..*ctx
            };
            let before = layout(&mut w, 320., c);
            key(&mut w, Key::ArrowDown, c);
            key(&mut w, Key::Enter, c);
            assert!(w.is_expanded("research"));
            let mut runs = w.runs().to_vec();
            runs.reverse();
            w.set_runs(runs);
            let after = layout(&mut w, 320., c);
            assert!(w.is_expanded("research"));
            if v == V::Expand {
                assert!(after.bounds.height > before.bounds.height);
                assert!(after.children.iter().any(|n| n.label.contains("Research")));
            } else {
                assert!(
                    after
                        .children
                        .iter()
                        .any(|n| n.label == "Back to all agents")
                );
                key(&mut w, Key::Escape, c);
                assert!(!w.is_expanded("research"));
            }
        }
    });
}
#[test]
fn run_controls_emit_stable_ids_and_prevent_obsolete_actions() {
    cases(|c| {
        let mut w = mount(V::Controls);
        press(&mut w, "Stop Research", c);
        assert_eq!(
            w.take_action(),
            Some(("research".into(), AgentRunAction::Stop))
        );
        assert!(w.take_action().is_none());
        press(&mut w, "Retry Tests", c);
        assert_eq!(
            w.take_action(),
            Some(("tests".into(), AgentRunAction::Retry))
        );
        let tree = layout(&mut w, 320., c);
        let button = tree
            .children
            .iter()
            .find(|n| n.label == "Stop Research")
            .unwrap_or_else(|| panic!("Missing Stop Research button"));
        let pos = button.bounds.center();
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
        w.set_runs(w.runs()[1..].to_vec());
        layout(&mut w, 320., c);
        w.handle_event(
            &Event::PointerUp {
                pos,
                button,
                modifiers,
            },
            c,
        );
        assert!(w.take_action().is_none());
    })
}
#[test]
fn merge_reveals_result_and_can_return_to_run_list() {
    cases(|c| {
        let mut w = mount(V::Merge);
        w.set_summary("Survey complete");
        let tree = layout(&mut w, 320., c);
        assert!(tree.children.iter().any(|n| n.label == "Survey complete"));
        press(&mut w, "Show runs", c);
        assert!(
            layout(&mut w, 320., c)
                .children
                .iter()
                .any(|n| n.label == "Hide agent runs")
        );
    });
}

#[test]
fn a_run_command_still_waiting_for_the_host_is_not_queued_again() {
    cases(|c| {
        let mut w = mount(V::Controls);
        press(&mut w, "Stop Research", c);
        press(&mut w, "Stop Research", c);
        assert!(w.take_action().is_some());
        assert!(w.take_action().is_none());
    })
}
