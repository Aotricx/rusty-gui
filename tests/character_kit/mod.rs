//! Shared by the tests of the character widgets.
#![allow(dead_code)]
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::*;

pub const FRAME: f32 = 1000. / 60.;

pub fn theme(mode: ThemeMode, preset_index: usize) -> Theme {
    ThemeSelection {
        preset_index,
        mode,
        ..ThemeSelection::default()
    }
    .build_theme()
}
pub fn host<W: Widget>(w: W, width: u32, height: u32) -> HeadlessHost<W> {
    HeadlessHost::new(w, Theme::default_dark(), width, height, 2., false)
}
pub fn still_theme() -> Theme {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    theme
}
pub fn still<W: Widget>(w: W, width: u32, height: u32) -> HeadlessHost<W> {
    HeadlessHost::new(w, still_theme(), width, height, 2., false)
}
/// Runs frames for `ms`, returning how many asked for a repaint.
pub fn run<W: Widget>(host: &mut HeadlessHost<W>, ms: f32) -> usize {
    let mut painted = 0;
    for _ in 0..(ms / FRAME).round() as usize {
        let r = host.dispatch(&Event::Tick { dt_ms: FRAME });
        painted += usize::from(r.needs_repaint);
        host.layout();
    }
    painted
}
pub fn pixels<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<u8> {
    host.render().data
}
pub fn click<W: Widget>(host: &mut HeadlessHost<W>, pos: Point) {
    host.dispatch(&Event::PointerMove(pos));
    host.dispatch(&down(pos));
    host.dispatch(&up(pos));
    host.layout();
}
pub fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
pub fn up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
pub fn key(key: Key) -> Event {
    Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    }
}
pub fn press<W: Widget>(host: &mut HeadlessHost<W>, k: Key) -> EventResponse {
    let r = host.dispatch(&key(k));
    host.layout();
    r
}
/// First node whose accessible name is `name`.
pub fn named(node: &LayoutNode, name: &str) -> Option<LayoutNode> {
    if node
        .semantics
        .as_ref()
        .is_some_and(|s| s.name.as_deref() == Some(name))
    {
        return Some(node.clone());
    }
    node.children.iter().find_map(|c| named(c, name))
}
pub fn node<W: Widget>(host: &mut HeadlessHost<W>, name: &str) -> LayoutNode {
    let root = host.layout();
    named(&root, name).unwrap_or_else(|| panic!("no {name:?} in {root:#?}"))
}
pub fn value(node: &LayoutNode) -> String {
    node.semantics
        .as_ref()
        .and_then(|s| s.value.as_ref())
        .map(AccessValue::display)
        .unwrap_or_default()
}
/// Audits a widget in every preset, both appearances, desktop and phone, wide and narrow.
pub fn audit_everywhere<W: Widget>(widths: &[u32], height: u32, make: impl Fn() -> W) {
    for preset in 0..BUILTIN_PRESETS.len() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for compact in [false, true] {
                for &width in widths {
                    let theme = theme(mode, preset);
                    let mut host = HeadlessHost::new(make(), theme, width, height, 1., compact);
                    let findings = host.audit();
                    assert!(
                        findings.is_empty(),
                        "preset {preset} {mode:?} compact {compact} width {width}: {findings:#?}"
                    );
                }
            }
        }
    }
}
/// Ticks, sizes and pointer places that no host should send.
pub fn abuse<W: Widget>(w: W) {
    let mut h = host(w, 320, 240);
    for dt in [f32::NAN, f32::INFINITY, -5., 0., 1e12] {
        h.dispatch(&Event::Tick { dt_ms: dt });
        h.layout();
    }
    for p in [
        Point::new(f32::NAN, 0.),
        Point::new(f32::INFINITY, -1e30),
        Point::new(-1e9, 1e9),
    ] {
        h.dispatch(&Event::PointerMove(p));
        h.dispatch(&down(p));
        h.dispatch(&up(p));
    }
    h.render();
    let theme = Theme::default_light();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.,
        compact: true,
        focus_visible: false,
    };
    let mut w = h.widget;
    for area in [
        Rect::ZERO,
        Rect::new(3., 3., 1., 400.),
        Rect::new(0., 0., 400., 1.),
    ] {
        w.measure(Constraints::loose(area.size()), &ctx);
        w.layout(area, &ctx);
        let mut p = Pixmap::new(16, 16, 2.);
        w.paint(&mut p.canvas(), &ctx);
    }
}
