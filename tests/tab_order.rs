//! Tab order: `tab_index`, roving focus groups, Shift+Tab and focus traps.
#![allow(clippy::expect_used, clippy::panic)]
use rusty_gui::{
    core::WindowId,
    error::LayoutError,
    event::{Event, Key, Modifiers},
    geometry::{Constraints, Point, Rect, Size},
    input::*,
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    runtime::*,
    tree::*,
    widget::{UiContext, WidgetId},
};
use std::any::TypeId;

fn id(n: u64) -> WidgetId {
    WidgetId::from_raw(n)
}
fn entry(n: u64, scope: Option<WidgetId>) -> FocusableEntry {
    FocusableEntry {
        id: id(n),
        enabled: true,
        scope,
    }
}
fn order(f: &mut FocusManager) -> Vec<u64> {
    f.tab_order().iter().map(|w| w.raw()).collect()
}

#[test]
fn positive_indices_first_then_document_order_negative_skipped() {
    let mut f = FocusManager::new();
    for n in 1..=6 {
        f.register(entry(n, None));
    }
    f.set_tab_index(id(4), 1);
    f.set_tab_index(id(6), 2);
    f.set_tab_index(id(5), 1); // ties keep document order: 4 before 5
    f.set_tab_index(id(2), -1);
    assert_eq!(order(&mut f), [4, 5, 6, 1, 3]);
    assert_eq!(f.tab_next(), Some(id(4)));
    assert_eq!(f.tab_next(), Some(id(5)));
    assert_eq!(f.tab_next(), Some(id(6)));
    assert_eq!(f.tab_next(), Some(id(1)));
    assert_eq!(f.tab_next(), Some(id(3)));
    assert_eq!(f.tab_next(), Some(id(4)), "wraps");
    assert_eq!(f.tab_prev(), Some(id(3)), "Shift+Tab wraps backwards");
    assert_eq!(f.tab_prev(), Some(id(1)));
    assert_eq!(f.tab_prev(), Some(id(6)));
    // Negative index is programmatically focusable and Tab continues from its position.
    assert!(f.focus(id(2)));
    assert_eq!(f.tab_next(), Some(id(3)));
    assert!(f.focus(id(2)));
    assert_eq!(f.tab_prev(), Some(id(1)));
}

#[test]
fn order_is_cached_and_rebuilt_lazily_on_change() {
    let mut f = FocusManager::new();
    f.register(entry(1, None));
    f.register(entry(2, None));
    assert_eq!(order(&mut f), [1, 2]);
    f.register(entry(3, None));
    assert_eq!(order(&mut f), [1, 2, 3]);
    f.set_tab_index(id(3), 1);
    assert_eq!(order(&mut f), [3, 1, 2]);
    f.on_widgets_removed(&[id(3)]);
    assert_eq!(order(&mut f), [1, 2]);
}

fn grouped() -> FocusManager {
    let mut f = FocusManager::new();
    for n in 1..=6 {
        f.register(entry(n, None));
    }
    f.define_group(id(100), GroupOrientation::Horizontal);
    for n in [2, 3, 4] {
        f.add_to_group(id(n), id(100));
    }
    f
}

#[test]
fn group_is_one_tab_stop_with_roving_member() {
    let mut f = grouped();
    assert_eq!(order(&mut f), [1, 2, 5, 6]);
    assert_eq!(f.tab_next(), Some(id(1)));
    assert_eq!(f.tab_next(), Some(id(2)));
    assert_eq!(f.tab_next(), Some(id(5)), "Tab leaves the group");
    // Arrows move within the group and the roving stop follows.
    f.focus(id(2));
    assert_eq!(f.group_key(Key::ArrowRight), Some(id(3)));
    assert_eq!(f.group_key(Key::ArrowDown), None, "wrong axis");
    assert_eq!(f.group_key(Key::End), Some(id(4)));
    assert_eq!(f.group_key(Key::ArrowRight), Some(id(2)), "wraps");
    assert_eq!(f.group_key(Key::ArrowLeft), Some(id(4)));
    f.focus(id(6));
    assert_eq!(f.tab_prev(), Some(id(5)));
    assert_eq!(
        f.tab_prev(),
        Some(id(4)),
        "re-enters at the last active member"
    );
    assert_eq!(f.group_key(Key::Home), Some(id(2)));
    f.focus(id(1));
    assert_eq!(f.group_key(Key::ArrowRight), None, "not in a group");
    assert_eq!(f.tab_next(), Some(id(2)));
}

#[test]
fn group_skips_disabled_members_and_follows_tab_index() {
    let mut f = grouped();
    f.set_tab_index(id(2), 1); // group's slot takes the leader's index
    assert_eq!(order(&mut f), [2, 1, 5, 6]);
    f.register(FocusableEntry {
        id: id(3),
        enabled: false,
        scope: None,
    });
    f.focus(id(2));
    assert_eq!(f.group_key(Key::ArrowRight), Some(id(4)));
    f.register(FocusableEntry {
        id: id(2),
        enabled: false,
        scope: None,
    });
    f.register(FocusableEntry {
        id: id(4),
        enabled: false,
        scope: None,
    });
    assert_eq!(order(&mut f), [1, 5, 6], "fully disabled group has no stop");
}

#[test]
fn modal_scope_traps_tab_in_both_directions() {
    let mut f = FocusManager::new();
    f.register(entry(1, None));
    f.register(entry(2, Some(id(50))));
    f.register(entry(3, Some(id(50))));
    f.register(entry(4, None));
    f.focus(id(4));
    f.push_scope(id(50), None);
    assert_eq!(order(&mut f), [2, 3]);
    assert_eq!(f.focused(), Some(id(2)));
    assert_eq!(f.tab_next(), Some(id(3)));
    assert_eq!(f.tab_next(), Some(id(2)));
    assert_eq!(f.tab_prev(), Some(id(3)));
    assert!(!f.focus(id(1)));
    f.pop_scope();
    assert_eq!(f.focused(), Some(id(4)));
    assert_eq!(order(&mut f), [1, 4]);
}

// ---------- End-to-end through ApplicationHost ----------

#[derive(Clone, Copy)]
struct Spec {
    name: &'static str,
    tab: i32,
    group: Option<GroupOrientation>,
    trap: bool,
    interactive: bool,
}
const fn stop(name: &'static str) -> Spec {
    Spec {
        name,
        tab: 0,
        group: None,
        trap: false,
        interactive: true,
    }
}

struct Node {
    spec: Spec,
    children: Vec<Element<'static, &'static str>>,
}
impl DeclarativeWidget<&'static str> for Node {
    fn tag(&self) -> TypeId {
        TypeId::of::<Node>()
    }
    fn children(&self) -> &[Element<'_, &'static str>] {
        &self.children
    }
    fn size(&self) -> Size {
        Size::new(300., 40.)
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let id = t.id();
        let mut kids = Vec::new();
        for (child, tree) in self.children.iter().zip(t.children_mut()) {
            kids.push(child.layout(tree, c, ctx)?);
        }
        let mut node = LayoutNode::new(
            id,
            self.spec.name,
            if self.spec.interactive {
                WidgetRole::Control
            } else {
                WidgetRole::Container
            },
            Rect::from_origin_size(Point::ZERO, c.constrain(self.size())),
        )
        .with_tab_index(self.spec.tab)
        .with_children(kids);
        if let Some(o) = self.spec.group {
            node = node.with_focus_group(o);
        }
        if self.spec.trap {
            node = node.with_focus_trap();
        }
        Ok(node)
    }
    fn event(
        &self,
        _: &mut Tree,
        _: &LayoutNode,
        _: &Event,
        _: &UiContext,
        _: &mut dyn MessageSink<&'static str>,
    ) -> EventStatus {
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
}
fn leaf(spec: Spec) -> Element<'static, &'static str> {
    Element::new(Node {
        spec,
        children: vec![],
    })
}
fn branch(
    spec: Spec,
    children: Vec<Element<'static, &'static str>>,
) -> Element<'static, &'static str> {
    Element::new(Node { spec, children })
}

struct App {
    modal: bool,
    // Cached regions: a roving group, a plain leaf, and a leaf inside the trap. Reused
    // subtrees must register exactly like walked ones (tab index, group, trap scope).
    toolbar: rusty_gui::widgets::Lazy<u8, &'static str>,
    plain: rusty_gui::widgets::Lazy<u8, &'static str>,
    ok: rusty_gui::widgets::Lazy<u8, &'static str>,
}
impl ReactiveApp for App {
    type Message = &'static str;
    fn new() -> (Self, Task<&'static str>) {
        (
            Self {
                modal: false,
                toolbar: Default::default(),
                plain: Default::default(),
                ok: Default::default(),
            },
            Task::none(),
        )
    }
    fn update(&mut self, m: &'static str) -> Task<&'static str> {
        self.modal = m == "open";
        Task::none()
    }
}
impl Application for App {
    fn view(&self, _: WindowId) -> Element<'_, &'static str> {
        let container = Spec {
            interactive: false,
            ..stop("root")
        };
        let toolbar = Spec {
            interactive: false,
            group: Some(GroupOrientation::Horizontal),
            ..stop("toolbar")
        };
        let mut kids = vec![
            leaf(stop("a")),
            self.toolbar.view(0, || {
                branch(
                    toolbar,
                    vec![leaf(stop("t1")), leaf(stop("t2")), leaf(stop("t3"))],
                )
            }),
            leaf(Spec {
                tab: 1,
                ..stop("first")
            }),
            leaf(Spec {
                tab: -1,
                ..stop("skipped")
            }),
            self.plain.view(0, || leaf(stop("z"))),
        ];
        if self.modal {
            kids.push(branch(
                Spec {
                    interactive: false,
                    trap: true,
                    ..stop("modal")
                },
                vec![self.ok.view(0, || leaf(stop("ok"))), leaf(stop("cancel"))],
            ));
        }
        branch(container, kids)
    }
}

fn press(h: &mut ApplicationHost<App>, key: Key, shift: bool) {
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers {
            shift,
            ..Modifiers::default()
        },
    });
}
fn focused_label(h: &ApplicationHost<App>) -> Option<String> {
    fn find(n: &LayoutNode, id: WidgetId) -> Option<String> {
        if n.id == id {
            return Some(n.label.clone());
        }
        n.children.iter().find_map(|c| find(c, id))
    }
    find(h.layout_node()?, h.focused()?)
}
fn host() -> ApplicationHost<App> {
    let mut h = ApplicationHost::<App>::with_driver(
        WindowId(1),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    h.render(300, 400, 1., false).expect("render");
    h
}

#[test]
fn host_orders_groups_and_reverses() {
    let mut h = host();
    let mut seen = Vec::new();
    for _ in 0..4 {
        press(&mut h, Key::Tab, false);
        seen.push(focused_label(&h).expect("focus"));
    }
    assert_eq!(
        seen,
        ["first", "a", "t1", "z"],
        "group is one stop; -1 skipped"
    );
    press(&mut h, Key::Tab, false);
    assert_eq!(focused_label(&h).as_deref(), Some("first"), "wraps");
    press(&mut h, Key::Tab, true);
    assert_eq!(focused_label(&h).as_deref(), Some("z"));
    press(&mut h, Key::Tab, true);
    assert_eq!(focused_label(&h).as_deref(), Some("t1"));
    // Arrow keys rove inside the toolbar; the roving stop is remembered for the next Tab.
    press(&mut h, Key::ArrowRight, false);
    assert_eq!(focused_label(&h).as_deref(), Some("t2"));
    press(&mut h, Key::ArrowDown, false);
    assert_eq!(
        focused_label(&h).as_deref(),
        Some("t2"),
        "wrong axis ignored"
    );
    press(&mut h, Key::Tab, false);
    assert_eq!(focused_label(&h).as_deref(), Some("z"));
    press(&mut h, Key::Tab, true);
    assert_eq!(focused_label(&h).as_deref(), Some("t2"));
}

#[test]
fn host_traps_focus_in_a_modal_and_restores_on_close() {
    let mut h = host();
    press(&mut h, Key::Tab, false);
    press(&mut h, Key::Tab, false);
    assert_eq!(focused_label(&h).as_deref(), Some("a"));
    h.sender().send("open");
    h.step();
    h.render(300, 400, 1., false).expect("render");
    assert_eq!(
        focused_label(&h).as_deref(),
        Some("ok"),
        "modal takes focus"
    );
    let mut seen = Vec::new();
    for _ in 0..3 {
        press(&mut h, Key::Tab, false);
        seen.push(focused_label(&h).expect("focus"));
    }
    assert_eq!(
        seen,
        ["cancel", "ok", "cancel"],
        "Tab never leaves the modal"
    );
    press(&mut h, Key::Tab, true);
    assert_eq!(focused_label(&h).as_deref(), Some("ok"));
    h.sender().send("close");
    h.step();
    h.render(300, 400, 1., false).expect("render");
    assert_eq!(
        focused_label(&h).as_deref(),
        Some("a"),
        "focus returns to the opener"
    );
}

/// Re-runs `view` (keeping `modal` as given) so every frame reconciles, lays out and registers.
fn rebuild(h: &mut ApplicationHost<App>, modal: bool) {
    h.sender().send(if modal { "open" } else { "noop" });
    h.step();
    h.scene(300, 400, 1., false).expect("scene");
}

#[test]
fn reused_lazy_subtrees_keep_groups_tab_indices_and_traps() {
    let mut h = host();
    for _ in 0..3 {
        rebuild(&mut h, false);
    }
    let mut seen = Vec::new();
    for _ in 0..5 {
        press(&mut h, Key::Tab, false);
        rebuild(&mut h, false);
        seen.push(focused_label(&h).expect("focus"));
    }
    assert_eq!(seen, ["first", "a", "t1", "z", "first"]);
    let stats = h.reuse_stats();
    assert!(
        stats.layouts_reused > 0 && stats.registrations_spliced > 0,
        "cached layouts are reused and plain subtrees spliced: {stats:?}"
    );
    press(&mut h, Key::Tab, true);
    press(&mut h, Key::Tab, true);
    rebuild(&mut h, false);
    press(&mut h, Key::ArrowRight, false);
    assert_eq!(
        focused_label(&h).as_deref(),
        Some("t2"),
        "group survives reuse"
    );

    for _ in 0..3 {
        rebuild(&mut h, true);
    }
    let mut seen = Vec::new();
    for _ in 0..3 {
        press(&mut h, Key::Tab, false);
        rebuild(&mut h, true);
        seen.push(focused_label(&h).expect("focus"));
    }
    assert_eq!(
        seen,
        ["cancel", "ok", "cancel"],
        "a cached leaf inside a trap stays trapped"
    );
}

#[test]
fn a_roving_group_keeps_its_member_across_a_rebuild() {
    let mut h = host();
    for _ in 0..3 {
        press(&mut h, Key::Tab, false);
    }
    press(&mut h, Key::ArrowRight, false);
    press(&mut h, Key::Tab, false);
    assert_eq!(focused_label(&h).as_deref(), Some("z"));
    rebuild(&mut h, false);
    press(&mut h, Key::Tab, true);
    assert_eq!(focused_label(&h).as_deref(), Some("t2"));
}

#[test]
fn moving_an_action_between_toolbars_removes_its_old_arrow_stop() {
    let mut f = grouped();
    f.focus(id(3));
    f.define_group(id(200), GroupOrientation::Vertical);
    f.add_to_group(id(3), id(200));
    f.add_to_group(id(5), id(200));
    assert_eq!(order(&mut f), [1, 2, 3, 6]);
    f.focus(id(2));
    assert_eq!(f.group_key(Key::ArrowRight), Some(id(4)));
    assert_eq!(f.tab_next(), Some(id(3)));
    assert_eq!(f.group_key(Key::ArrowDown), Some(id(5)));
}
