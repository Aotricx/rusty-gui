//! Context-aware key bindings: predicates, sequences, precedence, reverse lookup, availability,
#![allow(clippy::expect_used, clippy::panic)]
//! and end-to-end dispatch through `ApplicationHost`.
use rusty_gui::{
    core::WindowId,
    error::{KeyBindingError, LayoutError},
    event::{Event, Key},
    geometry::{Constraints, Point, Rect, Size},
    input::*,
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    runtime::*,
    tree::*,
    widget::UiContext,
    widgets::KeyScope,
};
use std::{any::TypeId, sync::Arc, time::Duration};

fn ctx(s: &str) -> KeyContext {
    KeyContext::parse(s).expect("valid context")
}
fn stack(parts: &[&str]) -> Vec<KeyContext> {
    parts.iter().map(|s| ctx(s)).collect()
}
fn ks(s: &str) -> Vec<Keystroke> {
    parse_keystrokes(s).expect("valid keystrokes")
}
fn one(s: &str) -> Keystroke {
    Keystroke::parse(s).expect("valid keystroke")
}

#[test]
fn context_parses_identifiers_and_pairs() {
    let c = ctx("Editor mode=full  readonly");
    assert!(c.contains("Editor") && c.contains("readonly") && c.contains("mode"));
    assert_eq!(c.get("mode"), Some("full"));
    assert_eq!(c.get("Editor"), None);
    assert!(!c.contains("Pane"));
    assert!(KeyContext::parse("a= b").is_err());
    assert!(KeyContext::parse("=x").is_err());
    assert!(KeyContext::parse("a$b").is_err());
    assert!(KeyContext::parse("").expect("empty ok").is_empty());
    assert_eq!(c.with_os(Os::Linux).get("os"), Some("linux"));
    assert_eq!(
        ctx("os=windows").with_os(Os::Linux).get("os"),
        Some("windows")
    );
}

#[test]
fn predicate_evaluation_table() {
    let editor = stack(&["Editor mode=full"]);
    let nested = stack(&["Workspace", "Pane", "Editor mode=full readonly"]);
    let rows: &[(&str, &[KeyContext], bool)] = &[
        ("Editor", &editor, true),
        ("Pane", &editor, false),
        ("!Pane", &editor, true),
        ("!Editor", &editor, false),
        ("mode == full", &editor, true),
        ("mode == vim", &editor, false),
        ("mode != vim", &editor, true),
        ("mode != full", &editor, false),
        ("missing != x", &editor, true),
        ("Editor && mode == full", &editor, true),
        ("Editor && mode == vim", &editor, false),
        ("Pane || Editor", &editor, true),
        ("Pane || Dock", &editor, false),
        ("!(Pane || Dock)", &editor, true),
        ("Editor && (Pane || mode == full)", &editor, true),
        ("Pane || Dock && Editor", &editor, false), // && binds tighter than ||
        ("Workspace > Editor", &nested, true),
        ("Pane > Editor", &nested, true),
        ("Workspace > Pane > Editor", &nested, true),
        ("Editor > Workspace", &nested, false),
        ("Workspace > Pane", &nested, false), // right side must match the deepest context
        ("Workspace > Editor && readonly", &nested, true),
        ("Workspace > Editor", &editor, false),
        ("Editor", &[], false),
        ("!Editor", &[], true),
    ];
    for (src, st, want) in rows {
        let p = ContextPredicate::parse(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert_eq!(p.eval(st), *want, "{src}");
    }
}

#[test]
fn predicate_depth_is_deepest_matching_level() {
    let st = stack(&["Workspace", "Pane", "Editor"]);
    let depth = |s: &str| ContextPredicate::parse(s).expect(s).depth_of(&st);
    assert_eq!(depth("Editor"), Some(3));
    assert_eq!(depth("Pane"), Some(2));
    assert_eq!(depth("Workspace"), Some(1));
    assert_eq!(depth("Dock"), None);
}

#[test]
fn malformed_predicates_error_without_panicking() {
    for bad in [
        "",
        "&&",
        "a &&",
        "|| a",
        "a b",
        "(a",
        "a)",
        "()",
        "!",
        "a == ",
        "== a",
        "a > ",
        "> a",
        "a = b",
        "a & b",
        "a | b",
        "a == b == c",
        "(a == b) == c",
        "a $ b",
        "!!",
        "a ! b",
    ] {
        match ContextPredicate::parse(bad) {
            Err(KeyBindingError::InvalidPredicate { input, .. }) => assert_eq!(input, bad),
            other => panic!("{bad:?} should fail, got {other:?}"),
        }
    }
    // Hostile nesting and length are errors, not stack overflows.
    for bad in [
        "(".repeat(100_000),
        "!".repeat(200),
        "a||".repeat(100_000) + "a",
    ] {
        assert!(ContextPredicate::parse(&bad).is_err());
    }
    let nested = "(".repeat(40) + "a" + &")".repeat(40);
    assert!(ContextPredicate::parse(&nested).is_ok());
    let message = ContextPredicate::parse("a &&")
        .expect_err("fails")
        .to_string();
    assert!(message.contains("a &&"), "{message}");
}

#[test]
fn keystroke_parsing_and_errors() {
    let k = one("cmd-shift-P");
    assert_eq!(k.key, Key::Character('p'));
    assert!(k.modifiers.meta && k.modifiers.shift && !k.modifiers.ctrl);
    assert_eq!(one("cmd--").key, Key::Character('-'));
    assert_eq!(one("ctrl-alt-enter").key, Key::Enter);
    assert_eq!(one("esc").key, Key::Escape);
    assert_eq!(one("space").key, Key::Character(' '));
    assert_eq!(ks("cmd-k cmd-s").len(), 2);
    for bad in [
        "",
        "cmd-",
        "cmd-cmd-k",
        "hyper-k",
        "cmd-banana",
        "cmd-shift",
    ] {
        assert!(
            matches!(
                Keystroke::parse(bad),
                Err(KeyBindingError::InvalidKeystroke { .. })
            ),
            "{bad}"
        );
    }
    assert!(parse_keystrokes("   ").is_err());
}

#[test]
fn display_formatting_per_os() {
    let seq = ks("cmd-k ctrl-shift-s");
    assert_eq!(format_keystrokes(&seq, Os::MacOs), "⌘K ⌃⇧S");
    assert_eq!(format_keystrokes(&seq, Os::Linux), "Super+K Ctrl+Shift+S");
    assert_eq!(format_keystrokes(&seq, Os::Windows), "Win+K Ctrl+Shift+S");
    let seq = ks("ctrl-k ctrl-s");
    assert_eq!(format_keystrokes(&seq, Os::Linux), "Ctrl+K Ctrl+S");
    assert_eq!(format_keystrokes(&ks("alt-enter"), Os::MacOs), "⌥↩");
    assert_eq!(
        format_keystrokes(&ks("alt-enter"), Os::Windows),
        "Alt+Enter"
    );
    assert_eq!(format_keystrokes(&ks("space"), Os::Linux), "Space");
}

const SAVE: ActionId = ActionId("save");
const SAVE_AS: ActionId = ActionId("save_as");
const CLOSE: ActionId = ActionId("close");
const CLEAR: ActionId = ActionId("clear");

fn dispatcher(clock: &FakeClock) -> KeyDispatcher {
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("ctrl-s", SAVE, None).expect("bind");
    b.bind("ctrl-k ctrl-s", SAVE_AS, Some("Workspace"))
        .expect("bind");
    KeyDispatcher::with_clock(b, Arc::new(clock.clone()))
}

#[test]
fn sequence_pending_then_complete() {
    let clock = FakeClock::new();
    let mut d = dispatcher(&clock);
    let st = stack(&["Workspace"]);
    let r = d.dispatch(one("ctrl-k"), &st);
    assert_eq!(r.outcome, DispatchOutcome::Pending);
    assert!(r.replay.is_empty());
    assert_eq!(d.pending(), &[one("ctrl-k")]);
    clock.advance(Duration::from_millis(400));
    let r = d.dispatch(one("ctrl-s"), &st);
    assert_eq!(r.outcome, DispatchOutcome::Matched(SAVE_AS));
    assert!(d.pending().is_empty() && d.deadline().is_none());
    // The sequence context isn't active elsewhere, so ctrl-k is simply unhandled.
    let r = d.dispatch(one("ctrl-k"), &stack(&["Other"]));
    assert_eq!(r.outcome, DispatchOutcome::Unhandled);
    assert_eq!(r.replay, [one("ctrl-k")]);
}

#[test]
fn sequence_times_out_and_replays() {
    let clock = FakeClock::new();
    let mut d = dispatcher(&clock).with_timeout(Duration::from_millis(500));
    let st = stack(&["Workspace"]);
    assert_eq!(
        d.dispatch(one("ctrl-k"), &st).outcome,
        DispatchOutcome::Pending
    );
    clock.advance(Duration::from_millis(499));
    assert!(d.poll().is_empty());
    clock.advance(Duration::from_millis(1));
    assert_eq!(d.poll(), [one("ctrl-k")]);
    assert!(d.pending().is_empty());
    // Expiry is also observed by the next keystroke, which then starts fresh (global ctrl-s).
    assert_eq!(
        d.dispatch(one("ctrl-k"), &st).outcome,
        DispatchOutcome::Pending
    );
    clock.advance(Duration::from_millis(600));
    let r = d.dispatch(one("ctrl-s"), &st);
    assert_eq!(r.replay, [one("ctrl-k")]);
    assert_eq!(r.outcome, DispatchOutcome::Matched(SAVE));
}

#[test]
fn non_matching_key_abandons_and_retries_fresh() {
    let clock = FakeClock::new();
    let mut d = dispatcher(&clock);
    let st = stack(&["Workspace"]);
    d.dispatch(one("ctrl-k"), &st);
    let r = d.dispatch(one("x"), &st);
    assert_eq!(r.outcome, DispatchOutcome::Unhandled);
    assert_eq!(r.replay, [one("ctrl-k"), one("x")]);
    // Non-matching second key that itself starts a new sequence stays pending.
    d.dispatch(one("ctrl-k"), &st);
    let r = d.dispatch(one("ctrl-k"), &st);
    assert_eq!(r.outcome, DispatchOutcome::Pending);
    assert_eq!(r.replay, [one("ctrl-k")]);
    // ... and one that is a full binding matches.
    let r = d.dispatch(one("ctrl-s"), &st);
    assert_eq!(r.outcome, DispatchOutcome::Matched(SAVE_AS));
}

#[test]
fn deeper_context_wins_then_later_binding() {
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("escape", CLOSE, None).expect("bind");
    b.bind("escape", ActionId("pane"), Some("Pane"))
        .expect("bind");
    b.bind("escape", CLEAR, Some("Editor")).expect("bind");
    // A shallower-context binding bound later must not beat a deeper one bound earlier.
    b.bind("escape", ActionId("workspace"), Some("Workspace"))
        .expect("bind");
    let esc = [one("escape")];
    let st = stack(&["Workspace", "Pane", "Editor"]);
    assert_eq!(b.resolve(&esc, &st), Resolution::Match(CLEAR));
    assert_eq!(
        b.resolve(&esc, &stack(&["Workspace", "Pane"])),
        Resolution::Match(ActionId("pane"))
    );
    assert_eq!(
        b.resolve(&esc, &stack(&["Workspace"])),
        Resolution::Match(ActionId("workspace"))
    );
    assert_eq!(b.resolve(&esc, &stack(&["Dock"])), Resolution::Match(CLOSE));
    // Equal depth: later wins.
    b.bind("escape", ActionId("later"), Some("Editor"))
        .expect("bind");
    assert_eq!(b.resolve(&esc, &st), Resolution::Match(ActionId("later")));
}

#[test]
fn unbind_disables_inherited_binding() {
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("ctrl-w", CLOSE, None).expect("bind");
    b.unbind("ctrl-w", Some("Terminal")).expect("unbind");
    let key = [one("ctrl-w")];
    assert_eq!(
        b.resolve(&key, &stack(&["Editor"])),
        Resolution::Match(CLOSE)
    );
    assert_eq!(
        b.resolve(&key, &stack(&["Workspace", "Terminal"])),
        Resolution::NoMatch
    );
    // Rebinding after the unbind in the same context re-enables it.
    b.bind("ctrl-w", ActionId("term_close"), Some("Terminal"))
        .expect("bind");
    assert_eq!(
        b.resolve(&key, &stack(&["Terminal"])),
        Resolution::Match(ActionId("term_close"))
    );
    // Unbinding a sequence prefix stops it from going pending.
    b.bind("ctrl-k ctrl-s", SAVE_AS, None).expect("bind");
    b.unbind("ctrl-k ctrl-s", Some("Terminal")).expect("unbind");
    assert_eq!(
        b.resolve(&[one("ctrl-k")], &stack(&["Editor"])),
        Resolution::Pending
    );
    assert_eq!(
        b.resolve(&[one("ctrl-k")], &stack(&["Terminal"])),
        Resolution::NoMatch
    );
}

#[test]
fn os_default_context_selects_platform_bindings() {
    let build = |os| {
        let mut b = KeyBindings::new().with_os(os);
        b.bind("cmd-s", SAVE, Some("os == macos")).expect("bind");
        b.bind("ctrl-s", SAVE, Some("os == linux || os == windows"))
            .expect("bind");
        b.bind("ctrl-s", SAVE_AS, Some("Editor && os == windows"))
            .expect("bind");
        b
    };
    let st = stack(&["Workspace", "Editor"]);
    let mac = build(Os::MacOs);
    assert_eq!(mac.resolve(&[one("cmd-s")], &st), Resolution::Match(SAVE));
    assert_eq!(mac.resolve(&[one("ctrl-s")], &st), Resolution::NoMatch);
    let win = build(Os::Windows);
    assert_eq!(
        win.resolve(&[one("ctrl-s")], &st),
        Resolution::Match(SAVE_AS)
    );
    assert_eq!(
        build(Os::Linux).resolve(&[one("ctrl-s")], &st),
        Resolution::Match(SAVE)
    );
}

#[test]
fn bad_binding_strings_report_errors_and_bind_nothing() {
    let mut b = KeyBindings::new();
    assert!(b.bind("cmd-", SAVE, None).is_err());
    assert!(b.bind("cmd-s", SAVE, Some("a &&")).is_err());
    assert!(b.bindings().is_empty());
}

#[test]
fn reverse_lookup_and_labels() {
    let mut b = KeyBindings::new().with_os(Os::MacOs);
    b.bind("cmd-s", SAVE, None).expect("bind");
    b.bind("cmd-k cmd-s", SAVE_AS, Some("Workspace"))
        .expect("bind");
    b.bind("cmd-alt-s", SAVE_AS, Some("Editor")).expect("bind");
    b.bind("escape", CLOSE, Some("Workspace")).expect("bind");
    b.bind("escape", CLEAR, Some("Editor")).expect("bind");
    let ws = stack(&["Workspace"]);
    let editor = stack(&["Workspace", "Editor"]);
    assert_eq!(b.shortcut_label(SAVE, &ws).as_deref(), Some("⌘S"));
    assert_eq!(b.shortcut_label(SAVE_AS, &ws).as_deref(), Some("⌘K ⌘S"));
    // Deeper-context binding is preferred; the shallower one stays listed second.
    assert_eq!(b.shortcut_label(SAVE_AS, &editor).as_deref(), Some("⌥⌘S"));
    assert_eq!(b.bindings_for_action(SAVE_AS, &editor).len(), 2);
    // Shadowed binding: CLOSE's escape resolves to CLEAR inside the editor.
    assert_eq!(b.shortcut_label(CLOSE, &editor), None);
    assert_eq!(b.shortcut_label(CLOSE, &ws).as_deref(), Some("Esc"));
    assert_eq!(b.shortcut_label(SAVE_AS, &[]), None);
    assert_eq!(b.shortcut_label(ActionId("nope"), &ws), None);
    let linux = b.clone().with_os(Os::Linux);
    assert_eq!(
        linux.shortcut_label(SAVE_AS, &ws).as_deref(),
        Some("Super+K Super+S")
    );
    let mut c = KeyBindings::new().with_os(Os::Linux);
    c.bind("ctrl-k ctrl-s", SAVE_AS, None).expect("bind");
    assert_eq!(
        c.shortcut_label(SAVE_AS, &[]).as_deref(),
        Some("Ctrl+K Ctrl+S")
    );
}

#[test]
fn availability_follows_focus_path() {
    let path = FocusPath::new()
        .with(FocusNode {
            id: None,
            context: ctx("Workspace"),
            actions: vec![SAVE, CLOSE],
        })
        .with(FocusNode {
            id: None,
            context: ctx("Editor"),
            actions: vec![CLEAR, SAVE],
        });
    assert!(path.is_action_available(SAVE) && path.is_action_available(CLEAR));
    assert!(!path.is_action_available(SAVE_AS));
    assert_eq!(path.available_actions(), [CLEAR, SAVE, CLOSE]);
    assert_eq!(path.contexts().len(), 2);
    assert!(FocusPath::new().available_actions().is_empty());
}

// ---------- End-to-end through ApplicationHost ----------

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
            if matches!(e, Event::TextInput(t) if t == "Q" || t == "q") {
                out.emit(if matches!(e, Event::TextInput(t) if t == "Q") {
                    "text-Q"
                } else {
                    "text-q"
                });
                return EventStatus::Captured;
            }
            if let Event::KeyDown {
                key: Key::Character(c),
                keypad,
                ..
            } = e
            {
                out.emit(if *keypad {
                    "keypad"
                } else if *c == 'x' {
                    "leaf-x"
                } else {
                    "leaf-key"
                });
                return EventStatus::Captured;
            }
        }
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
}

#[derive(Default)]
struct App {
    log: Vec<&'static str>,
}
impl ReactiveApp for App {
    type Message = &'static str;
    fn new() -> (Self, Task<&'static str>) {
        (Self::default(), Task::none())
    }
    fn update(&mut self, m: &'static str) -> Task<&'static str> {
        self.log.push(m);
        Task::none()
    }
}
impl Application for App {
    fn view(&self, _: WindowId) -> Element<'_, &'static str> {
        let editor = KeyScope::new(Element::new(Leaf))
            .context(ctx("Editor"))
            .on(CLEAR, || "clear")
            .on(SAVE, || "editor-save");
        let workspace = KeyScope::new(Element::new(editor))
            .context(ctx("Workspace"))
            .on(SAVE, || "workspace-save")
            .on(SAVE_AS, || "save-as")
            .on(CLOSE, || "close");
        Element::new(workspace)
    }
}

fn key(s: &str) -> Event {
    let k = one(s);
    Event::KeyDown {
        keypad: false,
        key: k.key,
        modifiers: k.modifiers,
    }
}

fn host(clock: &FakeClock) -> ApplicationHost<App> {
    let mut h = ApplicationHost::<App>::with_driver(
        WindowId(1),
        RuntimeDriver::with_fake_clock(clock.clone()),
    );
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("ctrl-s", SAVE, None).expect("bind");
    b.bind("ctrl-k ctrl-s", SAVE_AS, Some("Workspace"))
        .expect("bind");
    b.bind("escape", CLOSE, Some("Workspace")).expect("bind");
    b.bind("escape", CLEAR, Some("Editor")).expect("bind");
    h.set_keybindings(b);
    h.render(100, 50, 1., false).expect("render");
    assert!(h.dispatch(&key("tab")).request_focus);
    h
}

#[test]
fn host_routes_keys_through_scopes_to_nested_handlers() {
    let clock = FakeClock::new();
    let mut h = host(&clock);

    // Deepest scope declaring SAVE (Editor) handles it, not Workspace.
    assert!(h.dispatch(&key("ctrl-s")).handled);
    // Escape resolves to the deeper Editor binding.
    assert!(h.dispatch(&key("escape")).handled);
    // Two-key sequence: first key is swallowed, second completes; handler lives on Workspace.
    assert!(h.dispatch(&key("ctrl-k")).handled);
    assert_eq!(h.app().log, ["editor-save", "clear"]);
    assert!(h.dispatch(&key("ctrl-s")).handled);
    assert_eq!(h.app().log, ["editor-save", "clear", "save-as"]);
    // Unbound keys still reach the focused widget.
    assert!(h.dispatch(&key("x")).handled);
    assert_eq!(h.app().log.last(), Some(&"leaf-x"));
}

#[test]
fn host_replays_abandoned_sequence_after_timeout() {
    let clock = FakeClock::new();
    let mut h = host(&clock);
    // Plain keys the widget understands, bound as a sequence prefix to exercise replay.
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("x y", SAVE_AS, Some("Workspace")).expect("bind");
    h.set_keybindings(b);
    assert!(h.dispatch(&key("x")).handled); // pending, swallowed
    assert!(h.app().log.is_empty());
    h.render(100, 50, 1., false).expect("render");
    assert!(matches!(
        h.redraw_request(),
        rusty_gui::core::RedrawRequest::At(_)
    ));
    h.advance_time(Duration::from_millis(1200));
    assert_eq!(h.app().log, ["leaf-x"]); // replayed to the focused widget
    // A non-matching follow-up replays the prefix, then the new key.
    assert!(h.dispatch(&key("x")).handled);
    h.dispatch(&key("z"));
    assert_eq!(h.app().log, ["leaf-x", "leaf-x", "leaf-key"]);
    // Completing the sequence runs the action instead.
    h.dispatch(&key("x"));
    h.dispatch(&key("y"));
    assert_eq!(h.app().log.last(), Some(&"save-as"));
}

#[test]
fn an_abandoned_prefix_key_still_types_after_a_tick() {
    let clock = FakeClock::new();
    let mut h = host(&clock);
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("q w", SAVE_AS, Some("Workspace")).expect("bind");
    h.set_keybindings(b);
    // A platform that sends the text, and one that sends none for a consumed key.
    for (typed, expected) in [(Some("Q"), "text-Q"), (None, "text-q")] {
        let before = h.app().log.len();
        let response = h.dispatch(&key("q"));
        assert!(response.handled && response.request_tick);
        if let Some(text) = typed {
            h.dispatch(&Event::TextInput(text.to_owned()));
        }
        assert!(rusty_gui::Widget::wants_tick(&h));
        assert_eq!(h.app().log.len(), before);
        clock.advance(Duration::from_millis(1200));
        h.dispatch(&Event::Tick { dt_ms: 16. });
        h.step();
        assert_eq!(h.app().log[before..], ["leaf-key", expected]);
    }
}

#[test]
fn host_availability_and_labels_follow_focus() {
    let clock = FakeClock::new();
    let mut h = host(&clock);
    assert!(h.is_action_available(CLEAR) && h.is_action_available(SAVE_AS));
    assert!(!h.is_action_available(ActionId("unknown")));
    assert_eq!(h.available_actions(), [CLEAR, SAVE, SAVE_AS, CLOSE]);
    assert_eq!(h.shortcut_label(SAVE_AS).as_deref(), Some("Ctrl+K Ctrl+S"));
    assert_eq!(h.shortcut_label(CLOSE), None); // shadowed by Editor's escape
    assert_eq!(h.shortcut_label(CLEAR).as_deref(), Some("Esc"));
}

#[test]
fn host_without_keymap_is_unchanged() {
    let mut h = ApplicationHost::<App>::with_driver(
        WindowId(2),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    h.render(100, 50, 1., false).expect("render");
    h.dispatch(&key("tab"));
    // No keymap: ctrl-s is an ordinary key event for the focused leaf, not an action.
    h.dispatch(&key("ctrl-s"));
    h.dispatch(&key("x"));
    assert_eq!(h.app().log, ["leaf-key", "leaf-x"]);
    assert!(h.keybindings().is_none());
}

#[test]
fn actions_without_a_handler_fall_through_to_the_widget() {
    let clock = FakeClock::new();
    let mut h = host(&clock);
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("x", ActionId("undeclared"), None).expect("bind");
    h.set_keybindings(b);
    assert!(h.dispatch(&key("x")).handled);
    assert_eq!(h.app().log, ["leaf-x"]);
}

#[test]
fn layout_audit_stays_clean_with_scopes() {
    use rusty_gui::probe;
    let mut h = host(&FakeClock::new());
    h.render(100, 50, 1., false).expect("render");
    let layout = h.layout_node().expect("layout");
    assert!(probe::audit_tree(layout, Rect::new(0., 0., 100., 50.), false).is_empty());
}

// ---------- Key scopes inside cached `Lazy` subtrees ----------

#[derive(Default)]
struct LazyApp {
    log: Vec<&'static str>,
    cached: rusty_gui::widgets::Lazy<u8, &'static str>,
}
impl ReactiveApp for LazyApp {
    type Message = &'static str;
    fn new() -> (Self, Task<&'static str>) {
        (Self::default(), Task::none())
    }
    fn update(&mut self, m: &'static str) -> Task<&'static str> {
        self.log.push(m);
        Task::none()
    }
}
impl Application for LazyApp {
    fn view(&self, _: WindowId) -> Element<'_, &'static str> {
        let editor = self.cached.view(0, || {
            Element::new(
                KeyScope::new(Element::new(Leaf))
                    .context(ctx("Editor"))
                    .on(SAVE, || "editor-save"),
            )
        });
        Element::new(
            KeyScope::new(editor)
                .context(ctx("Workspace"))
                .on(SAVE, || "workspace-save")
                .on(SAVE_AS, || "save-as"),
        )
    }
}

#[test]
fn lazy_wrapped_scope_handles_actions_and_keeps_its_cache() {
    let clock = FakeClock::new();
    let mut h = ApplicationHost::<LazyApp>::with_driver(
        WindowId(1),
        RuntimeDriver::with_fake_clock(clock.clone()),
    );
    let mut b = KeyBindings::new().with_os(Os::Linux);
    b.bind("ctrl-s", SAVE, None).expect("bind");
    b.bind("ctrl-k ctrl-s", SAVE_AS, Some("Workspace"))
        .expect("bind");
    h.set_keybindings(b);
    h.scene(100, 50, 1., false).expect("scene");
    assert!(h.dispatch(&key("tab")).request_focus);
    h.scene(100, 50, 1., false).expect("scene");
    h.scene(100, 50, 1., false).expect("scene");

    // The Editor scope inside `Lazy` still owns SAVE (deepest handler wins).
    assert!(h.dispatch(&key("ctrl-s")).handled);
    assert_eq!(h.app().log, ["editor-save"]);

    // A swallowed sequence prefix runs read-only scope discovery; the cached subtree survives.
    assert!(h.dispatch(&key("ctrl-k")).handled);
    h.scene(100, 50, 1., false).expect("scene");
    assert!(
        h.last_frame_reuse_stats().paints_reused > 0,
        "key-scope discovery must not invalidate cached Lazy subtrees: {:?}",
        h.last_frame_reuse_stats()
    );
}

#[test]
fn unbound_numpad_keys_retain_their_origin_in_a_keymap() {
    let mut h = host(&FakeClock::new());
    h.dispatch(&Event::KeyDown {
        key: Key::Character('1'),
        modifiers: Default::default(),
        keypad: true,
    });
    assert_eq!(h.app().log, ["keypad"]);
}
