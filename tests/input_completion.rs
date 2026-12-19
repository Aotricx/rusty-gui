//! Scope discovery through custom containers, bound keys vs text input, subscriptions seeing
//! consumed keys, the `secondary` modifier alias and `KeyBindingError` conversion.
#![allow(clippy::expect_used, clippy::panic)]
use rusty_gui::{
    core::WindowId,
    error::{Error, KeyBindingError, LayoutError},
    event::{Event, Key, Modifiers},
    geometry::{Constraints, Point, Rect, Size},
    input::*,
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    runtime::*,
    tree::*,
    widget::UiContext,
    widgets::KeyScope,
};
use std::{
    any::TypeId,
    sync::{Arc, Mutex},
};

const SAVE: ActionId = ActionId("save");

/// Custom container that never overrides `operate`.
struct Wrap<'a> {
    children: Vec<Element<'a, &'static str>>,
}
impl<'a> DeclarativeWidget<&'static str> for Wrap<'a> {
    fn tag(&self) -> TypeId {
        TypeId::of::<Wrap<'static>>()
    }
    fn children(&self) -> &[Element<'_, &'static str>] {
        &self.children
    }
    fn size(&self) -> Size {
        Size::new(100., 50.)
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let id = t.id();
        let mut nodes = Vec::new();
        for (child, tree) in self.children.iter().zip(t.children_mut()) {
            nodes.push(child.layout(tree, c, ctx)?);
        }
        Ok(LayoutNode::new(
            id,
            "Wrap",
            WidgetRole::Container,
            Rect::new(0., 0., 100., 50.),
        )
        .with_children(nodes))
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<&'static str>,
    ) -> EventStatus {
        for ((child, tree), node) in self.children.iter().zip(t.children_mut()).zip(&l.children) {
            if child.event(tree, node, e, ctx, out).is_captured() {
                return EventStatus::Captured;
            }
        }
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
}

struct Leaf;
impl DeclarativeWidget<&'static str> for Leaf {
    fn tag(&self) -> TypeId {
        TypeId::of::<Self>()
    }
    fn size(&self) -> Size {
        Size::new(100., 50.)
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        _: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        Ok(LayoutNode::new(
            t.id(),
            "Leaf",
            WidgetRole::Control,
            Rect::from_origin_size(Point::ZERO, c.constrain(self.size())),
        ))
    }
    fn event(
        &self,
        _: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<&'static str>,
    ) -> EventStatus {
        if ctx.is_focused(l.id) {
            match e {
                Event::TextInput(_) => {
                    out.emit("text");
                    return EventStatus::Captured;
                }
                Event::KeyDown {
                    key: Key::Character('q'),
                    ..
                } => {
                    out.emit("leaf-q");
                    return EventStatus::Captured;
                }
                _ => {}
            }
        }
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
}

type Seen = Arc<Mutex<Vec<(String, KeyHandling)>>>;

struct App {
    log: Vec<&'static str>,
    seen: Seen,
}
impl ReactiveApp for App {
    type Message = &'static str;
    fn new() -> (Self, Task<&'static str>) {
        (
            Self {
                log: Vec::new(),
                seen: Seen::default(),
            },
            Task::none(),
        )
    }
    fn update(&mut self, m: &'static str) -> Task<&'static str> {
        self.log.push(m);
        Task::none()
    }
    fn subscription(&self) -> Subscription<&'static str> {
        let seen = Arc::clone(&self.seen);
        Subscription::keyboard_with_handling(SubscriptionId(1), move |e, h| {
            if let Event::KeyDown {
                key: Key::Character(c),
                ..
            } = e
            {
                seen.lock().expect("lock").push((c.to_string(), h));
                return Some("sub");
            }
            None
        })
    }
}
impl Application for App {
    fn view(&self, _: WindowId) -> Element<'_, &'static str> {
        let scope = KeyScope::new(Element::new(Leaf))
            .context(KeyContext::parse("Editor").expect("ctx"))
            .on(SAVE, || "save");
        Element::new(Wrap {
            children: vec![Element::new(scope)],
        })
    }
}

fn key(s: &str) -> Event {
    let k = Keystroke::parse_for(s, Os::Linux).expect("keystroke");
    Event::KeyDown {
        keypad: false,
        key: k.key,
        modifiers: k.modifiers,
    }
}

fn host() -> ApplicationHost<App> {
    let mut h = ApplicationHost::<App>::with_driver(
        WindowId(1),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("secondary-s", SAVE, Some("Editor")).expect("bind");
    b.bind("s", SAVE, Some("Editor")).expect("bind");
    b.bind("g g", SAVE, Some("Editor")).expect("bind");
    h.set_keybindings(b);
    h.render(100, 50, 1., false).expect("render");
    h.dispatch(&key("tab"));
    h
}

#[test]
fn scopes_below_a_custom_container_are_discovered_without_forwarding() {
    let mut h = host();
    assert!(h.focus_path().is_action_available(SAVE));
    assert_eq!(h.available_actions(), [SAVE]);
    assert!(h.dispatch(&key("ctrl-s")).handled);
    assert_eq!(h.app().log.last(), Some(&"save"));
}

#[test]
fn bound_printable_key_suppresses_its_text_input() {
    let mut h = host();
    assert!(h.dispatch(&key("s")).handled);
    let before = h.app().log.len();
    assert!(
        h.dispatch(&Event::TextInput("s".into())).handled,
        "swallowed"
    );
    assert_eq!(h.app().log.len(), before, "widget never sees the text");
    // Only one commit is suppressed.
    h.dispatch(&Event::TextInput("s".into()));
    assert_eq!(h.app().log.last(), Some(&"text"));
    // Pending sequence keys are suppressed too, and an unbound key still types.
    assert!(h.dispatch(&key("g")).handled);
    h.dispatch(&Event::TextInput("g".into()));
    assert_ne!(h.app().log.last(), Some(&"text"));
    h.dispatch(&key("x"));
    h.dispatch(&Event::TextInput("x".into()));
    assert_eq!(h.app().log.last(), Some(&"text"));
    // A stale suppression is dropped by the next key event.
    h.dispatch(&key("s"));
    h.dispatch(&Event::KeyUp {
        key: Key::Character('s'),
        modifiers: Modifiers::default(),
    });
    h.dispatch(&Event::TextInput("s".into()));
    assert_eq!(h.app().log.last(), Some(&"text"));
}

#[test]
fn subscriptions_see_consumed_keys_with_a_flag() {
    let mut h = host();
    let seen = Arc::clone(&h.app().seen);
    seen.lock().expect("lock").clear();
    h.dispatch(&key("s")); // matched
    h.dispatch(&key("g")); // pending
    h.dispatch(&key("q")); // unbound: replay of g then q
    h.dispatch(&key("x")); // plain
    let seen = seen.lock().expect("lock").clone();
    let flags: Vec<(&str, KeyHandling)> = seen.iter().map(|(c, h)| (c.as_str(), *h)).collect();
    assert_eq!(
        flags,
        [
            ("s", KeyHandling::ConsumedByBinding),
            ("g", KeyHandling::ConsumedByBinding),
            ("q", KeyHandling::Unhandled),
            ("x", KeyHandling::Unhandled),
        ],
        "each press is delivered exactly once"
    );
}

#[test]
fn secondary_resolves_per_os_and_errors_convert() {
    let mac = Keystroke::parse_for("secondary-s", Os::MacOs).expect("mac");
    assert!(mac.modifiers.meta && !mac.modifiers.ctrl);
    let linux = Keystroke::parse_for("secondary-s", Os::Windows).expect("win");
    assert!(linux.modifiers.ctrl && !linux.modifiers.meta);
    assert_eq!(format_keystrokes(&[mac], Os::MacOs), "⌘S");
    assert_eq!(format_keystrokes(&[linux], Os::Linux), "Ctrl+S");
    assert!(Keystroke::parse_for("secondary-ctrl-s", Os::Linux).is_err());
    assert!(Keystroke::parse_for("secondary-cmd-s", Os::Linux).is_ok());
    let mut b = KeyBindings::new().with_os(Os::MacOs);
    b.bind("secondary-k secondary-s", SAVE, None).expect("bind");
    assert_eq!(b.shortcut_label(SAVE, &[]), Some("⌘K ⌘S".into()));

    let err: Error = Keystroke::parse("hyper-k").expect_err("bad").into();
    assert!(matches!(
        err,
        Error::KeyBinding(KeyBindingError::InvalidKeystroke { .. })
    ));
    assert!(err.to_string().contains("key binding error"));
}
