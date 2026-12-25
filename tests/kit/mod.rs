//! What the tests of single widgets share: a host, the four settings, and hands and keys.
#![allow(dead_code)]
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

pub type Host<T> = HeadlessHost<T>;

/// Dark and light, desktop and touch.
pub const SETTINGS: [(bool, bool); 4] =
    [(true, false), (true, true), (false, false), (false, true)];

pub fn theme(dark: bool) -> Theme {
    if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    }
}
/// A dark desktop window of `w` by `h`.
pub fn host<T: Widget>(widget: T, w: u32, h: u32) -> Host<T> {
    ready(HeadlessHost::new(widget, theme(true), w, h, 2., false))
}
/// As it is after the first frame.
fn ready<T: Widget>(mut h: Host<T>) -> Host<T> {
    h.layout();
    h.dispatch(&nudge());
    h
}
/// The same with motion turned off.
pub fn still<T: Widget>(widget: T, w: u32, h: u32) -> Host<T> {
    let mut theme = theme(true);
    theme.motion.reduced = true;
    ready(HeadlessHost::new(widget, theme, w, h, 2., false))
}
/// No finding of the geometry probe in any setting.
pub fn audit<T: Widget>(w: u32, h: u32, make: impl Fn() -> T) {
    for (dark, compact) in SETTINGS {
        let mut host = HeadlessHost::new(make(), theme(dark), w, h, 2., compact);
        let found = host.audit();
        assert!(
            found.is_empty(),
            "dark={dark} compact={compact}: {found:#?}"
        );
    }
}
/// An event that means nothing, after which a host knows whether frames are wanted.
pub fn nudge() -> Event {
    Event::PointerMove(Point::new(-50., -50.))
}
pub fn key(key: Key) -> Event {
    chord(key, Modifiers::default())
}
pub fn chord(key: Key, modifiers: Modifiers) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers,
    }
}
pub fn key_up(key: Key) -> Event {
    Event::KeyUp {
        key,
        modifiers: Modifiers::default(),
    }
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
pub fn click<T: Widget>(h: &mut Host<T>, at: Point) {
    h.dispatch(&Event::PointerMove(at));
    h.dispatch(&down(at));
    h.dispatch(&up(at));
}
pub fn drag<T: Widget>(h: &mut Host<T>, from: Point, to: Point) {
    h.dispatch(&Event::PointerMove(from));
    h.dispatch(&down(from));
    for i in 1..=4 {
        let k = i as f32 / 4.;
        h.dispatch(&Event::PointerMove(Point::new(
            from.x + (to.x - from.x) * k,
            from.y + (to.y - from.y) * k,
        )));
    }
    h.dispatch(&up(to));
}
/// Moves the focus into the widget as the Tab key does.
pub fn tab<T: Widget>(h: &mut Host<T>) {
    h.layout();
    h.perform_accessibility_action(h.widget.id(), &AccessAction::Focus);
}
pub fn find<'a>(n: &'a LayoutNode, name: &str) -> Option<&'a LayoutNode> {
    let said = n.semantics.as_ref().and_then(|s| s.name.as_deref());
    if n.label == name || said == Some(name) {
        return Some(n);
    }
    n.children.iter().find_map(|c| find(c, name))
}
pub fn at<T: Widget>(h: &mut Host<T>, name: &str) -> Rect {
    let root = h.layout();
    let Some(node) = find(&root, name) else {
        panic!("nothing is called {name}")
    };
    node.bounds
}
/// Lets time pass in steps of a frame, as a window does: what changed is laid out first.
pub fn wait<T: Widget>(h: &mut Host<T>, ms: f32) {
    let mut left = ms;
    h.layout();
    h.dispatch(&Event::Tick { dt_ms: 0. });
    while left > 0. {
        h.step_tick(left.min(16.));
        h.layout();
        left -= 16.;
    }
}
/// Saves a picture for the eye when `RUSTY_GUI_EVIDENCE` names a folder.
pub fn evidence<T: Widget>(h: &mut Host<T>, name: &str) {
    if let Ok(folder) = std::env::var("RUSTY_GUI_EVIDENCE") {
        let _ = h.render_to_png(format!("{folder}/{name}.png"));
    }
}
