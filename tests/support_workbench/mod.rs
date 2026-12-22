//! Shared checks for the workbench widget tests.
#![allow(dead_code)]
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::theme_presets::{BUILTIN_PRESETS, ThemeSelection};
use rusty_gui::{AccessAction, AccessibilityNode, ThemeMode};

pub const DESKTOP: u32 = 760;

/// A host as tall as the widget needs at `width`.
pub fn host_at<W: Widget>(widget: W, theme: Theme, width: u32, compact: bool) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(widget, theme, width, 200, 2., compact);
    fit(&mut h);
    h
}
pub fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    host_at(widget, Theme::default_dark(), DESKTOP, false)
}
pub fn reduced<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    host_at(widget, theme, DESKTOP, false)
}

/// Resizes the window to what the widget needs now, padding included.
pub fn fit<W: Widget>(h: &mut HeadlessHost<W>) {
    let spare = (
        h.padding.left + h.padding.right,
        h.padding.top + h.padding.bottom,
    );
    h.layout();
    let height = {
        let ctx = h.context();
        let max = Size::new(h.width as f32 - spare.0, f32::INFINITY);
        h.widget.measure(Constraints::loose(max), &ctx).height
    };
    h.height = (height + spare.1).ceil().max(1.) as u32;
    h.layout();
}

/// Audits both appearances on desktop and touch, narrow and wide, at rest and with the keyboard
/// ring, and every preset once. Interactive targets must keep their distance on touch.
pub fn audit_all<W: Widget>(name: &str, make: impl Fn() -> W) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [
            (DESKTOP, false),
            (320, false),
            (1200, false),
            (320, true),
            (390, true),
            (800, true),
        ] {
            let mut h = host_at(make(), theme.clone(), width, compact);
            check(
                &mut h,
                &format!("{name} {width} compact={compact}"),
                compact,
            );
            h.focused = Some(h.widget.id());
            check(
                &mut h,
                &format!("{name} focused {width} compact={compact}"),
                compact,
            );
            h.render();
        }
    }
    for preset_index in 0..BUILTIN_PRESETS.len() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = ThemeSelection {
                preset_index,
                mode,
                ..ThemeSelection::default()
            }
            .build_theme();
            let mut h = host_at(make(), theme, DESKTOP, false);
            check(
                &mut h,
                &format!("{name} preset {preset_index} {mode:?}"),
                false,
            );
        }
    }
}

fn check<W: Widget>(h: &mut HeadlessHost<W>, what: &str, compact: bool) {
    let findings = h.audit();
    assert!(findings.is_empty(), "{what}: {findings:#?}");
    let mut targets = Vec::new();
    collect(&h.layout(), &mut targets);
    for (i, (a, ra)) in targets.iter().enumerate() {
        for (b, rb) in &targets[i + 1..] {
            assert!(
                !ra.overlaps(rb, 0.5),
                "{what}: {a:?} {ra:?} covers {b:?} {rb:?}"
            );
            if compact {
                let gap = (rb.x - ra.right())
                    .max(ra.x - rb.right())
                    .max(rb.y - ra.bottom())
                    .max(ra.y - rb.bottom());
                assert!(gap >= 7.5, "{what}: {a:?} and {b:?} are {gap} apart");
            }
        }
    }
}
fn collect(n: &LayoutNode, out: &mut Vec<(String, Rect)>) {
    if n.interactive {
        out.push((n.label.clone(), n.bounds));
    }
    for c in &n.children {
        collect(c, out);
    }
}

pub fn press(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}
pub fn shift(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    }
}
pub fn focus<W: Widget>(h: &mut HeadlessHost<W>) {
    h.layout();
    h.focused = Some(h.widget.id());
}
pub fn keys<W: Widget>(h: &mut HeadlessHost<W>, keys: &[Key]) {
    for k in keys {
        h.dispatch(&press(*k));
        h.layout();
    }
}
pub fn type_text<W: Widget>(h: &mut HeadlessHost<W>, text: &str) {
    for c in text.chars() {
        h.dispatch(&press(Key::Character(c)));
        h.dispatch(&Event::TextInput(c.to_string()));
        h.layout();
    }
}
pub fn click<W: Widget>(h: &mut HeadlessHost<W>, pos: Point) {
    fit(h);
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&Event::PointerMove(pos));
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    fit(h);
}
pub fn names<W: Widget>(h: &mut HeadlessHost<W>) -> Vec<String> {
    h.accessibility_tree()
        .iter()
        .map(|n| n.label.clone())
        .collect()
}
/// The first node whose accessible name starts with `name`.
pub fn find<W: Widget>(h: &mut HeadlessHost<W>, name: &str) -> Option<AccessibilityNode> {
    let tree = h.accessibility_tree();
    let exact = tree.iter().find(|n| n.label == name).cloned();
    exact.or_else(|| tree.iter().find(|n| n.label.starts_with(name)).cloned())
}
pub fn node<W: Widget>(h: &mut HeadlessHost<W>, name: &str) -> AccessibilityNode {
    match find(h, name) {
        Some(n) => n,
        None => panic!("no node named {name:?}; have {:#?}", names(h)),
    }
}
pub fn click_on<W: Widget>(h: &mut HeadlessHost<W>, name: &str) {
    fit(h);
    let at = node(h, name).bounds.center();
    click(h, at);
}
pub fn assistive_press<W: Widget>(h: &mut HeadlessHost<W>, name: &str) {
    let id = node(h, name).id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    fit(h);
}
/// Delivers `ms` in display frames while the widget asks for them. Returns the frames used.
pub fn run<W: Widget>(h: &mut HeadlessHost<W>, ms: f32) -> usize {
    let mut frames = 0;
    let mut left = ms;
    while left > 0. {
        let dt = left.min(16.);
        if h.step_tick(dt).is_none() {
            break;
        }
        frames += 1;
        left -= dt;
    }
    h.layout();
    frames
}
pub fn assert_still<W: Widget>(h: &mut HeadlessHost<W>) {
    h.layout();
    assert!(
        !h.is_tick_armed(),
        "a settled widget must not ask for frames"
    );
}
pub fn same_pixels(a: &rusty_gui::Pixmap, b: &rusty_gui::Pixmap) -> bool {
    a.data == b.data
}
/// Frames must be drawn from recorded shapes, never by reading the window back.
pub fn assert_gpu<W: Widget>(h: &mut HeadlessHost<W>) {
    assert!(
        h.pixel_reading_call().is_none(),
        "reads pixels at {:?}",
        h.pixel_reading_call()
    );
}

/// Every run of text on the screen with its box, in the order it is painted.
pub fn drawn<W: Widget>(h: &mut HeadlessHost<W>) -> Vec<(String, Rect)> {
    let scene = h.record_scene();
    let text = |c: rusty_gui::scene::DrawCommand| match c.primitive {
        rusty_gui::scene::Primitive::TextRun(t) => Some((t.text, c.bounds)),
        _ => None,
    };
    scene.commands.into_iter().filter_map(text).collect()
}

/// What a screen reader says after `change`.
pub fn announced<W: Widget>(
    h: &mut HeadlessHost<W>,
    change: impl FnOnce(&mut HeadlessHost<W>),
) -> Vec<String> {
    fit(h);
    let before = h.accessibility_tree();
    change(h);
    fit(h);
    let after = h.accessibility_tree();
    rusty_gui::diff_trees(&before, &after)
        .into_iter()
        .filter_map(|c| match c {
            rusty_gui::AccessibilityChange::Announcement { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}
/// Every id in the accessibility tree belongs to one node.
pub fn assert_distinct<W: Widget>(h: &mut HeadlessHost<W>) {
    let mut seen = std::collections::HashSet::new();
    let layout = h.layout();
    for c in &layout.children {
        assert!(seen.insert(c.id), "{:?} appears twice", c.label);
    }
}
