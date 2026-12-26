//! `Router`: pointer capture, hover exit, half-open hit testing, topmost wins, keyboard
//! delivery, Tab traversal (leaf and nested), focus bookkeeping and broadcasts.

use std::cell::RefCell;
use std::rc::Rc;

use rusty_gui::prelude::*;

type Log = Rc<RefCell<Vec<String>>>;

struct Probe {
    id: WidgetId,
    name: &'static str,
    log: Log,
    accept_press: bool,
    focus_on_press: bool,
    handle_tab: bool,
}

impl Probe {
    fn new(name: &'static str, log: &Log) -> Self {
        Self {
            id: WidgetId::next(),
            name,
            log: log.clone(),
            accept_press: true,
            focus_on_press: true,
            handle_tab: false,
        }
    }
}

impl Widget for Probe {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(10.0, 10.0))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id, self.name, WidgetRole::Control, r)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let what = match e {
            Event::PointerMove(p) if p.x < 0.0 => "leave".to_string(),
            Event::PointerMove(_) => "move".into(),
            Event::PointerDown { .. } => "down".into(),
            Event::PointerUp { .. } => "up".into(),
            Event::KeyDown { key: Key::Tab, .. } => "tab".into(),
            Event::KeyDown { .. } => "key".into(),
            Event::TextInput(t) => format!("text:{t}"),
            Event::FocusLost => "focuslost".into(),
            Event::LongPress { .. } => "hold".into(),
            _ => "other".into(),
        };
        self.log.borrow_mut().push(format!(
            "{}:{}:{}",
            self.name,
            what,
            if ctx.is_focused(self.id) { "F" } else { "-" }
        ));
        match e {
            Event::PointerDown { .. } if self.accept_press => EventResponse {
                handled: true,
                request_focus: self.focus_on_press,
                ..EventResponse::HANDLED_REPAINT
            },
            Event::KeyDown { key: Key::Tab, .. } if self.handle_tab => {
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown { key: Key::Tab, .. } => EventResponse::IGNORED,
            Event::KeyDown { .. } | Event::TextInput(_) => EventResponse::HANDLED_REPAINT,
            _ => EventResponse::IGNORED,
        }
    }
}

fn down(x: f32, y: f32) -> Event {
    Event::PointerDown {
        pos: Point::new(x, y),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(x: f32, y: f32) -> Event {
    Event::PointerUp {
        pos: Point::new(x, y),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn tab(shift: bool) -> Event {
    Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers {
            shift,
            ..Modifiers::default()
        },
    }
}

struct Fixture {
    theme: Theme,
    container: WidgetId,
    log: Log,
    a: Probe,
    b: Probe,
    c: Probe,
    router: Router<u32>,
}

impl Fixture {
    fn new() -> Self {
        let log: Log = Rc::default();
        Self {
            theme: Theme::default_dark(),
            container: WidgetId::next(),
            a: Probe::new("a", &log),
            b: Probe::new("b", &log),
            c: Probe::new("c", &log),
            log,
            router: Router::new(),
        }
    }
    fn ctx(&self, focused: Option<WidgetId>) -> UiContext<'_> {
        UiContext {
            theme: &self.theme,
            focused,
            scale_factor: 1.0,
            compact: false,
            focus_visible: true,
        }
    }
    // a: x 0..10, b: 10..20 (adjacent), c: 5..15 overlapping on top.
    fn route(&mut self, e: &Event, own_focus: bool, nested: bool, with_c: bool) -> EventResponse {
        let container = self.container;
        let theme = self.theme.clone();
        let ctx = UiContext {
            theme: &theme,
            focused: own_focus.then_some(container),
            scale_factor: 1.0,
            compact: false,
            focus_visible: true,
        };
        let mut items = vec![
            RouteItem::leaf(1, Rect::new(0.0, 0.0, 10.0, 10.0), &mut self.a),
            RouteItem::leaf(2, Rect::new(10.0, 0.0, 10.0, 10.0), &mut self.b),
        ];
        if with_c {
            items.push(RouteItem::leaf(
                3,
                Rect::new(5.0, 20.0, 10.0, 10.0),
                &mut self.c,
            ));
        }
        if nested {
            for i in &mut items {
                i.nested = true;
            }
        }
        self.router.route(container, &mut items, e, &ctx)
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.borrow_mut())
    }
}

#[test]
fn half_open_hits_give_shared_edges_to_the_later_child() {
    let mut f = Fixture::new();
    f.route(&down(9.99, 5.0), false, false, false);
    assert_eq!(f.take(), ["a:down:-"]);
    f.route(&up(9.99, 5.0), false, false, false);
    f.take();
    f.route(&down(10.0, 5.0), false, false, false);
    assert_eq!(
        f.take(),
        ["a:down:-", "a:leave:-", "b:down:-"],
        "x = 10 belongs to b only"
    );
    f.route(&up(10.0, 5.0), false, false, false);
    f.take();
    let r = f.route(&down(20.0, 5.0), false, false, false);
    // Only the focused child (b) hears the miss; nothing is hit or captured.
    assert!(
        !r.handled && f.router.captured().is_none(),
        "right edge is exclusive"
    );
    assert_eq!(f.take(), ["b:down:-"]);
}

#[test]
fn topmost_child_wins_overlap() {
    let mut f = Fixture::new();
    // Make c overlap b.
    let container = f.container;
    let theme = f.theme.clone();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.0,
        compact: false,
        focus_visible: false,
    };
    let mut items = vec![
        RouteItem::leaf(1, Rect::new(0.0, 0.0, 20.0, 20.0), &mut f.a),
        RouteItem::leaf(3, Rect::new(5.0, 5.0, 10.0, 10.0), &mut f.c),
    ];
    f.router.route(container, &mut items, &down(8.0, 8.0), &ctx);
    assert_eq!(f.take(), ["c:down:-"]);
}

#[test]
fn press_captures_moves_and_release_until_pointer_up() {
    let mut f = Fixture::new();
    f.route(&down(5.0, 5.0), false, false, false);
    f.take();
    assert_eq!(f.router.captured(), Some(&1));
    f.route(
        &Event::PointerMove(Point::new(15.0, 5.0)),
        false,
        false,
        false,
    );
    assert_eq!(
        f.take(),
        ["a:move:-"],
        "captured child keeps receiving moves"
    );
    f.route(&up(15.0, 5.0), false, false, false);
    assert_eq!(f.take(), ["a:up:-"], "release goes to the captured child");
    assert_eq!(f.router.captured(), None);
    f.route(
        &Event::PointerMove(Point::new(15.0, 5.0)),
        false,
        false,
        false,
    );
    assert_eq!(f.take(), ["a:leave:-", "b:move:-"]);
}

#[test]
fn hover_exit_is_reported_when_leaving_all_children() {
    let mut f = Fixture::new();
    f.route(
        &Event::PointerMove(Point::new(5.0, 5.0)),
        false,
        false,
        false,
    );
    assert_eq!(f.router.hovered(), Some(&1));
    f.take();
    let r = f.route(
        &Event::PointerMove(Point::new(100.0, 100.0)),
        false,
        false,
        false,
    );
    assert!(r.needs_repaint);
    assert_eq!(f.take(), ["a:leave:-"]);
    assert_eq!(f.router.hovered(), None);
    f.route(
        &Event::PointerMove(Point::new(5.0, 5.0)),
        false,
        false,
        false,
    );
    f.take();
    f.route(&Event::FocusLost, false, false, false);
    assert_eq!(f.router.hovered(), None);
    assert!(f.take().iter().all(|l| l.contains("focuslost")));
}

#[test]
fn focus_follows_requests_and_gates_keyboard_delivery() {
    let mut f = Fixture::new();
    let r = f.route(&down(5.0, 5.0), false, false, false);
    assert!(r.request_focus);
    f.route(&up(5.0, 5.0), false, false, false);
    f.take();
    assert_eq!(f.router.focused(), Some(&1));
    // Container not focused: keys are not delivered.
    let key = Event::KeyDown {
        keypad: false,
        key: Key::Character('x'),
        modifiers: Modifiers::default(),
    };
    assert!(!f.route(&key, false, false, false).handled);
    assert!(f.take().is_empty());
    // Focused: delivered to the focused child, which sees itself focused.
    assert!(f.route(&key, true, false, false).handled);
    assert_eq!(f.take(), ["a:key:F"]);
    f.route(&Event::TextInput("z".into()), true, false, false);
    assert_eq!(f.take(), ["a:text:z:F"]);
    // Pressing another child moves focus; the old child hears the press too.
    f.route(&down(15.0, 5.0), true, false, false);
    assert_eq!(f.take(), ["a:down:F", "a:leave:F", "b:down:-"]);
    assert_eq!(f.router.focused(), Some(&2));
    // Something else owns focus: the router forgets its child.
    f.route(
        &Event::PointerMove(Point::new(1.0, 1.0)),
        false,
        false,
        false,
    );
    let other = f.ctx(Some(WidgetId::next())).focused;
    let theme = f.theme.clone();
    let ctx = UiContext {
        theme: &theme,
        focused: other,
        scale_factor: 1.0,
        compact: false,
        focus_visible: true,
    };
    let container = f.container;
    let mut items = vec![RouteItem::leaf(
        1,
        Rect::new(0.0, 0.0, 10.0, 10.0),
        &mut f.a,
    )];
    f.router.route(
        container,
        &mut items,
        &Event::PointerMove(Point::new(1.0, 1.0)),
        &ctx,
    );
    assert_eq!(f.router.focused(), None);
}

#[test]
fn tab_walks_children_forward_and_back_then_leaves() {
    let mut f = Fixture::new();
    // Entering from outside focuses the first child.
    let r = f.route(&tab(false), false, false, true);
    assert!(r.handled && r.request_focus);
    assert_eq!(f.router.focused(), Some(&1));
    f.take();
    f.route(&tab(false), true, false, true);
    assert_eq!(f.router.focused(), Some(&2));
    f.route(&tab(false), true, false, true);
    assert_eq!(f.router.focused(), Some(&3));
    // Leaf children never receive the entry Tab as input (an editor would insert a tab),
    // but the focused child is offered the Tab first.
    let logged = f.take();
    assert!(logged.iter().all(|l| !l.ends_with("tab:-")), "{logged:?}");
    let r = f.route(&tab(false), true, false, true);
    assert!(
        r.release_focus && !r.handled,
        "past the last child focus leaves"
    );
    assert_eq!(f.router.focused(), None);
    // Shift+Tab from outside enters at the end, then walks back.
    f.route(&tab(true), false, false, true);
    assert_eq!(f.router.focused(), Some(&3));
    f.route(&tab(true), true, false, true);
    assert_eq!(f.router.focused(), Some(&2));
    f.take();
}

#[test]
fn child_that_handles_tab_keeps_it_and_nested_children_get_the_entry_tab() {
    let mut f = Fixture::new();
    f.a.handle_tab = true;
    f.route(&tab(false), false, true, false);
    let entry = f.take();
    assert_eq!(
        entry,
        ["a:tab:F"],
        "nested child receives the entry Tab while focused"
    );
    // a consumes the next Tab itself, so focus stays.
    f.route(&tab(false), true, true, false);
    assert_eq!(f.router.focused(), Some(&1));
    f.take();
    f.a.handle_tab = false;
    f.route(&tab(false), true, true, false);
    assert_eq!(f.router.focused(), Some(&2));
    // Non-focusable children are skipped.
    let container = f.container;
    let theme = f.theme.clone();
    let ctx = UiContext {
        theme: &theme,
        focused: Some(container),
        scale_factor: 1.0,
        compact: false,
        focus_visible: true,
    };
    f.router.set_focused(Some(1));
    let mut items = vec![
        RouteItem::leaf(1, Rect::ZERO, &mut f.a),
        RouteItem::leaf(2, Rect::ZERO, &mut f.b).with_focusable(false),
        RouteItem::leaf(3, Rect::ZERO, &mut f.c),
    ];
    f.router.route(container, &mut items, &tab(false), &ctx);
    assert_eq!(f.router.focused(), Some(&3));
}

#[test]
fn retain_drops_vanished_children_and_ctx_names_only_the_focused_child() {
    let mut f = Fixture::new();
    f.route(&down(5.0, 5.0), false, false, false);
    f.route(
        &Event::PointerMove(Point::new(5.0, 5.0)),
        false,
        false,
        false,
    );
    f.router.retain(|k| *k != 1);
    assert!(
        f.router.focused().is_none()
            && f.router.hovered().is_none()
            && f.router.captured().is_none()
    );
    f.router.set_focused(Some(2));
    let container = f.container;
    let theme = f.theme.clone();
    let focused_ctx = UiContext {
        theme: &theme,
        focused: Some(container),
        scale_factor: 1.0,
        compact: false,
        focus_visible: true,
    };
    let (ida, idb) = (f.a.id(), f.b.id());
    assert_eq!(
        f.router.child_ctx(container, &2, idb, &focused_ctx).focused,
        Some(idb)
    );
    assert_eq!(
        f.router.child_ctx(container, &1, ida, &focused_ctx).focused,
        None
    );
    assert_eq!(
        f.router.child_ctx(container, &2, idb, &f.ctx(None)).focused,
        None
    );
    assert_eq!(
        f.router
            .paint_ctx(container, Some(idb), &focused_ctx)
            .focused,
        Some(idb)
    );
    assert_eq!(
        f.router
            .paint_ctx(container, Some(idb), &f.ctx(None))
            .focused,
        None
    );
}

#[test]
fn window_events_are_broadcast_and_pointer_position_is_exposed() {
    let mut f = Fixture::new();
    f.route(&Event::Tick { dt_ms: 16.0 }, false, false, true);
    assert_eq!(f.take().len(), 3);
    assert_eq!(
        Event::PointerMove(Point::new(1.0, 2.0)).pointer_position(),
        Some(Point::new(1.0, 2.0))
    );
    assert_eq!(Event::FocusLost.pointer_position(), None);
    assert_eq!(
        down(3.0, 4.0).pointer_position(),
        Some(Point::new(3.0, 4.0))
    );
}

#[test]
fn a_held_finger_reaches_only_what_is_under_it() {
    let mut f = Fixture::new();
    let hold = Event::LongPress {
        pos: Point::new(12., 5.),
    };
    f.route(&hold, false, false, false);
    assert_eq!(f.take(), ["b:hold:-"]);
}

/// Three controls in a row that pass Tab on, as a form inside a form does.
struct Trio {
    id: WidgetId,
    parts: [Probe; 3],
    router: Router<usize>,
}
impl Trio {
    fn new(names: [&'static str; 3], log: &Log) -> Self {
        Self {
            id: WidgetId::next(),
            parts: names.map(|name| Probe::new(name, log)),
            router: Router::new(),
        }
    }
}
impl Widget for Trio {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(30., 10.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id, "Trio", WidgetRole::Container, r)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut items: Vec<_> = (self.parts.iter_mut().enumerate())
            .map(|(i, w)| RouteItem::leaf(i, Rect::new(i as f32 * 10., 0., 10., 10.), w))
            .collect();
        self.router.route(self.id, &mut items, e, ctx)
    }
}

#[test]
fn tab_goes_through_forms_inside_a_form_and_out_at_the_end() {
    let log: Log = Rc::default();
    let theme = Theme::default_dark();
    for back in [false, true] {
        let mut first = Trio::new(["a", "b", "c"], &log);
        let mut second = Trio::new(["d", "e", "f"], &log);
        let own = WidgetId::next();
        let ctx = UiContext {
            theme: &theme,
            focused: Some(own),
            scale_factor: 1.,
            compact: false,
            focus_visible: true,
        };
        let mut router = Router::new();
        let mut order = String::new();
        loop {
            let mut items = [
                RouteItem::nested(0, Rect::new(0., 0., 30., 10.), &mut first),
                RouteItem::nested(1, Rect::new(30., 0., 30., 10.), &mut second),
            ];
            let response = router.route(own, &mut items, &tab(back), &ctx);
            if !response.handled {
                assert!(response.release_focus, "it lets go at the end");
                break;
            }
            // Typing arrives at the one control that has the keyboard.
            log.borrow_mut().clear();
            router.route(own, &mut items, &Event::TextInput("x".into()), &ctx);
            order += &log.borrow()[0][..1];
            assert!(order.len() < 10, "Tab goes round in circles: {order}");
        }
        assert_eq!(order, if back { "fedcba" } else { "abcdef" });
    }
}
