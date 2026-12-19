//! Debug overlay and inspector: behaviour, accessibility, and probe audits of their panels.
#![allow(clippy::expect_used, clippy::unwrap_used, dead_code)]
#[path = "../examples/inspector.rs"]
mod demo;
use demo::Demo;
use rusty_gui::{
    AccessRole,
    core::{LayerId, WindowId},
    devtools::{self, FrameTimes},
    event::{Event, Key, Modifiers, MouseButton},
    geometry::{Point, Rect},
    layout::LayoutNode,
    probe,
    runtime::{ApplicationHost, FakeClock, RuntimeDriver},
    theme::Theme,
};
use std::time::Duration;

fn host(theme: Theme) -> ApplicationHost<Demo> {
    let mut host = ApplicationHost::<Demo>::with_driver(
        WindowId::next(),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    )
    .with_theme(theme);
    host.install_devtools_bindings();
    host
}

fn configs() -> Vec<(Theme, bool)> {
    let mut out = Vec::new();
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            out.push((theme.clone(), compact));
        }
    }
    out
}

fn key(host: &mut ApplicationHost<Demo>, key: Key) {
    host.dispatch(&Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    });
}
fn chord(host: &mut ApplicationHost<Demo>, c: char) {
    host.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Character(c),
        modifiers: Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::default()
        },
    });
}
fn click(host: &mut ApplicationHost<Demo>, pos: Point) {
    let (modifiers, button) = (Modifiers::default(), MouseButton::Left);
    host.dispatch(&Event::PointerMove(pos));
    host.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    host.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
}
fn find<'a>(node: &'a LayoutNode, label: &str) -> Option<&'a LayoutNode> {
    if node.label == label {
        Some(node)
    } else {
        node.children.iter().find_map(|c| find(c, label))
    }
}
fn center(host: &ApplicationHost<Demo>, label: &str) -> Point {
    find(host.layout_node().expect("layout"), label)
        .expect(label)
        .bounds
        .center()
}

#[test]
fn frame_time_window_reports_nearest_rank_percentiles() {
    let mut times = FrameTimes::new(100);
    assert_eq!(times.percentile(95.), Duration::ZERO);
    for ms in 1..=100 {
        times.record(Duration::from_millis(ms));
    }
    assert_eq!(times.len(), 100);
    assert_eq!(times.percentile(50.), Duration::from_millis(50));
    assert_eq!(times.percentile(95.), Duration::from_millis(95));
    assert_eq!(times.percentile(99.), Duration::from_millis(99));
    times.record(Duration::from_millis(500));
    assert_eq!(times.len(), 100, "the window rolls");
    assert_eq!(times.percentile(100.), Duration::from_millis(500));
    assert_eq!(times.percentile(0.), Duration::from_millis(2));
}

#[test]
fn overlay_toggles_by_binding_paints_after_the_frame_and_never_invalidates() {
    let mut h = host(Theme::default_dark());
    let plain = h.scene(760, 440, 1., false).expect("scene");
    assert!(!h.debug_overlay());
    chord(&mut h, 'd');
    assert!(h.debug_overlay(), "ctrl-shift-d toggles");
    assert!(h.redraw_request() != rusty_gui::core::RedrawRequest::None);
    let with = h.scene(760, 440, 1., false).expect("scene");
    let (base, tools): (Vec<_>, Vec<_>) = with
        .commands
        .iter()
        .partition(|c| c.layer != devtools::LAYER);
    assert!(!tools.is_empty() && tools.iter().all(|c| c.layer > LayerId::TOOLTIP));
    assert_eq!(
        base.len(),
        plain.commands.len(),
        "the app's own scene is untouched"
    );
    assert!(
        base.iter()
            .zip(&plain.commands)
            .all(|(a, b)| a.primitive == b.primitive),
        "no base primitive changed"
    );
    // Reuse is unaffected: the cached subtree is replayed, never repainted, with the overlay on.
    h.scene(760, 440, 1., false).expect("scene");
    let stats = h.last_frame_reuse_stats();
    assert!(
        stats.paints_reused > 0 && stats.paints_recorded == 0,
        "{stats:?}"
    );
    // The panel reports what the frame did.
    let tree = h.accessibility_tree().expect("tree");
    let panel = tree
        .find_by_name("Debug overlay")
        .expect("overlay is exposed");
    assert!(
        panel
            .children
            .iter()
            .any(|c| c.label.starts_with("Frame ms"))
    );
    assert!(
        panel
            .children
            .iter()
            .any(|c| c.label.starts_with("Primitives"))
    );
    assert!(h.frame_times().len() >= 2);
    chord(&mut h, 'd');
    assert!(!h.debug_overlay());
    assert!(
        h.accessibility_tree()
            .expect("tree")
            .find_by_name("Debug overlay")
            .is_none()
    );
}

#[test]
fn inspector_picks_walks_and_reports_with_probe_findings() {
    let mut h = host(Theme::default_light());
    h.scene(760, 440, 1., false).expect("scene");
    chord(&mut h, 'i');
    assert!(h.inspector().is_active());
    // Pointer events are captured: the Save button never sees the click.
    let save = center(&h, "Save changes");
    click(&mut h, save);
    assert_eq!(h.app().saved(), 0, "clicks pick, they do not press");
    let report = h.inspector_report().expect("selection");
    assert_eq!(report.label, "Save changes");
    assert_eq!(report.access_role, "Button");
    assert!(report.findings.is_empty(), "{:?}", report.findings);
    // The undersized control carries a live probe finding with its rectangle outlined.
    let tiny = center(&h, "Tiny toggle");
    click(&mut h, tiny);
    let report = h.inspector_report().expect("selection");
    assert_eq!(report.label, "Tiny toggle");
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.kind == probe::FindingKind::SmallHitTarget)
    );
    assert_eq!(report.finding_rects.len(), report.findings.len());
    assert_eq!(report.finding_rects[0], report.bounds);
    // Keyboard walking: up = parent, down = child, left/right = sibling.
    key(&mut h, Key::ArrowUp);
    let parent = h.inspector_report().expect("selection");
    assert_eq!(parent.label, "Settings page");
    assert_eq!(parent.path.len(), 1);
    key(&mut h, Key::ArrowDown);
    assert_eq!(h.inspector_report().expect("r").label, "Selectable text");
    key(&mut h, Key::ArrowRight);
    assert_eq!(h.inspector_report().expect("r").label, "Save changes");
    key(&mut h, Key::ArrowLeft);
    key(&mut h, Key::ArrowLeft);
    assert_eq!(
        h.inspector_report().expect("r").label,
        "Selectable text",
        "clamped at the first sibling"
    );
    // Memoized subtree status is reported for elements inside a Lazy.
    let summary = center(&h, "Summary");
    h.dispatch(&Event::PointerMove(summary));
    h.scene(760, 440, 1., false).expect("scene");
    h.scene(760, 440, 1., false).expect("scene");
    click(&mut h, summary);
    h.scene(760, 440, 1., false).expect("scene");
    let report = h.inspector_report().expect("selection");
    assert!(
        report.reuse.contains("Lazy") || report.reuse.contains("paint"),
        "{}",
        report.reuse
    );
    // Escape clears the selection first, then leaves the inspector; keys then flow normally.
    key(&mut h, Key::Escape);
    assert!(h.inspector().is_active() && h.inspector().selected().is_none());
    key(&mut h, Key::Escape);
    assert!(!h.inspector().is_active());
    click(&mut h, save);
    assert_eq!(h.app().saved(), 1, "pointer input reaches the app again");
}

#[test]
fn inspector_is_exposed_to_assistive_technology() {
    let mut h = host(Theme::default_dark());
    h.scene(760, 440, 1., false).expect("scene");
    chord(&mut h, 'i');
    let tiny = center(&h, "Tiny toggle");
    click(&mut h, tiny);
    let tree = h.accessibility_tree().expect("tree");
    let panel = tree.find_by_name("Inspector").expect("inspector panel");
    assert_eq!(
        panel.access_role,
        AccessRole::Status,
        "selection changes are announced"
    );
    assert!(
        panel
            .description
            .as_deref()
            .is_some_and(|d| d.contains("Tiny toggle"))
    );
    assert!(panel.children.iter().all(|c| !c.interactive));
    assert!(
        panel
            .children
            .iter()
            .any(|c| c.label.contains("SmallHitTarget")),
        "findings are readable as text, not only as colour"
    );
}

#[test]
fn panels_pass_the_probe_in_every_configuration() {
    for (theme, compact) in configs() {
        let (w, h) = if compact { (390, 640) } else { (760, 440) };
        let mut host = host(theme);
        host.scene(w, h, 1., compact).expect("scene");
        host.set_debug_overlay(true);
        // Overlay only, inspector idle, inspector with a finding, inspector with a clean pick.
        for step in 0..4 {
            match step {
                1 => host.set_inspector(true),
                2 => {
                    let p = center(&host, "Tiny toggle");
                    click(&mut host, p);
                }
                3 => {
                    let p = center(&host, "Save changes");
                    click(&mut host, p);
                }
                _ => {}
            }
            host.scene(w, h, 1., compact).expect("scene");
            let viewport = Rect::new(0., 0., w as f32, h as f32);
            let panels = host.devtools_layout();
            assert_eq!(panels.len(), 1 + usize::from(step >= 1));
            for panel in &panels {
                let findings = probe::audit_tree(panel, viewport, compact);
                assert!(
                    findings.is_empty(),
                    "step {step} compact {compact}: {findings:?}"
                );
                for line in &panel.children {
                    assert!(line.bounds.height >= 12., "content text stays >= 12px");
                }
            }
            if step >= 1 {
                assert!(
                    panels[0].bounds.intersection(&panels[1].bounds).is_none(),
                    "the two panels never cover each other"
                );
            }
        }
    }
}
