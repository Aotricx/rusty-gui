//! Layer-aware dropdown (`PickList`): type-ahead, placeholder, change tracking, and a popup that
//! paints and hit-tests above later siblings, inside forms and inside scrolling lists.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::*;
use rusty_gui::*;
use std::{cell::RefCell, rc::Rc};

const OPTIONS: [&str; 6] = ["Alpha", "Apricot", "Beta", "Gamma", "Delta", "Epsilon"];

/// Shares a dropdown with the test while a container owns it.
struct Shared(Rc<RefCell<PickList>>);
impl Widget for Shared {
    fn id(&self) -> WidgetId {
        self.0.borrow().id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.borrow().measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.borrow_mut().layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.borrow().paint(c, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.borrow_mut().handle_event(e, ctx)
    }
    fn wants_tick(&self) -> bool {
        self.0.borrow().wants_tick()
    }
}

fn ctx(theme: &Theme, compact: bool, focused: Option<WidgetId>) -> UiContext<'_> {
    UiContext {
        theme,
        focused,
        scale_factor: 2.,
        compact,
        focus_visible: true,
    }
}
fn key_ev(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
fn typed(w: &mut PickList, text: &str, c: &UiContext<'_>) {
    for ch in text.chars() {
        w.handle_event(&key_ev(Key::Character(ch)), c);
    }
}
fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn find(node: &LayoutNode, name: &str) -> Option<Rect> {
    if node.label == name {
        Some(node.bounds)
    } else {
        node.children.iter().find_map(|n| find(n, name))
    }
}
fn rect(node: &LayoutNode, name: &str) -> Rect {
    find(node, name).unwrap_or_else(|| panic!("missing {name}"))
}

#[test]
fn type_ahead_moves_the_active_row_and_expires_on_demand() {
    let t = Theme::default_dark();
    let mut p = PickList::new(OPTIONS);
    let c = ctx(&t, false, Some(p.id()));
    p.layout(Rect::new(10., 10., 200., 32.), &c);
    p.handle_event(&key_ev(Key::ArrowDown), &c);
    assert!(p.is_open());
    let r = p.handle_event(&key_ev(Key::Character('g')), &c);
    assert!(
        r.handled && r.request_tick,
        "type-ahead asks for an expiry tick"
    );
    assert_eq!(p.active_index(), Some(3));
    // Further letters extend the prefix: "ap" finds Apricot, not Alpha.
    p.handle_event(&key_ev(Key::Character('a')), &c);
    assert_eq!(
        p.active_index(),
        Some(3),
        "'ga' matches nothing and keeps the row"
    );
    // Let the buffer expire, then "ap" starts fresh.
    p.handle_event(&Event::Tick { dt_ms: 2000. }, &c);
    assert!(!p.wants_tick());
    typed(&mut p, "ap", &c);
    assert_eq!(p.active_index(), Some(1));
    // Repeating one letter cycles through the rows starting with it.
    p.handle_event(&Event::Tick { dt_ms: 2000. }, &c);
    p.handle_event(&key_ev(Key::Character('a')), &c);
    assert_eq!(
        p.active_index(),
        Some(0),
        "next 'a' row after Apricot wraps to Alpha"
    );
    p.handle_event(&Event::Tick { dt_ms: 2000. }, &c);
    typed(&mut p, "e", &c);
    assert_eq!(p.active_index(), Some(5));
    p.handle_event(&key_ev(Key::Enter), &c);
    assert!(!p.is_open());
    assert_eq!(p.selected(), Some(5));
    assert_eq!(p.take_changed(), Some(5));
    assert_eq!(p.take_changed(), None);
}

#[test]
fn type_ahead_on_the_closed_trigger_selects_directly() {
    let t = Theme::default_light();
    let mut p = PickList::new(OPTIONS);
    let c = ctx(&t, false, Some(p.id()));
    p.layout(Rect::new(10., 10., 200., 32.), &c);
    typed(&mut p, "d", &c);
    assert!(!p.is_open());
    assert_eq!(p.selected(), Some(4));
    assert_eq!(p.take_changed(), Some(4));
    // Shortcuts with a command modifier are never type-ahead.
    let r = p.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::Character('b'),
            modifiers: Modifiers {
                meta: true,
                ..Modifiers::default()
            },
        },
        &c,
    );
    assert!(!r.handled);
    assert_eq!(p.selected(), Some(4));
    // An unfocused dropdown ignores typing.
    let blur = ctx(&t, false, None);
    assert!(!p.handle_event(&key_ev(Key::Character('b')), &blur).handled);
}

#[test]
fn placeholder_change_tracking_and_option_replacement() {
    let t = Theme::default_dark();
    let mut p = PickList::new(OPTIONS).with_placeholder("Choose one");
    assert_eq!(p.selected(), None);
    assert_eq!(p.take_changed(), None);
    let c = ctx(&t, false, Some(p.id()));
    p.layout(Rect::new(10., 10., 200., 32.), &c);
    p.handle_event(&key_ev(Key::Enter), &c);
    assert!(p.is_open());
    p.handle_event(&key_ev(Key::Enter), &c);
    assert_eq!(p.selected(), Some(0));
    assert_eq!(p.take_changed(), Some(0));
    // Re-committing the same row is not a change.
    p.handle_event(&key_ev(Key::Enter), &c);
    p.handle_event(&key_ev(Key::Enter), &c);
    assert_eq!(p.take_changed(), None);
    let previous_width = p.preferred_width(&c);
    p.set_options(["One", "Two with a significantly longer display name"]);
    assert!(p.preferred_width(&c) > previous_width);
    assert_eq!(p.selected(), None, "replacing options clears the selection");
    p.set_selected(1);
    assert_eq!(p.selected(), Some(1));
    assert_eq!(
        p.take_changed(),
        None,
        "programmatic selection is not a user change"
    );
}

fn form(list: &Rc<RefCell<PickList>>, theme: Theme, compact: bool) -> HeadlessHost<Column> {
    let layers = Rc::new(RefCell::new(LayerStack::new()));
    let taken = std::mem::replace(&mut *list.borrow_mut(), PickList::new(OPTIONS));
    *list.borrow_mut() = taken.with_layers(layers);
    let column = Column::new()
        .with_gap(8.)
        .push(Shared(list.clone()))
        .push(Button::new("Save"))
        .push(Button::new("Cancel"));
    let mut host = HeadlessHost::new(column, theme, 320, 280, 2., compact);
    host.layout();
    list.borrow_mut()
        .set_viewport(Rect::new(0., 0., 320., 280.));
    host.layout();
    host
}

#[test]
fn popup_hit_tests_above_later_siblings_in_a_form() {
    let list = Rc::new(RefCell::new(PickList::new(OPTIONS)));
    let mut h = form(&list, Theme::default_dark(), false);
    let trigger = h.layout().children[0].bounds;
    let cancel = rect(&h.layout(), "Cancel");
    h.dispatch(&down(trigger.center()));
    h.dispatch(&up(trigger.center()));
    assert!(list.borrow().is_open());
    let node = h.layout();
    let row = rect(&node, "Apricot");
    let overlap = row
        .intersection(&cancel)
        .map_or(Point::ZERO, |r| r.center());
    assert!(
        overlap != Point::ZERO,
        "popup row overlaps the Cancel button"
    );
    h.dispatch(&down(overlap));
    h.dispatch(&up(overlap));
    assert_eq!(list.borrow().selected(), Some(1));
    assert!(!list.borrow().is_open());
    // The press was swallowed by the popup, so Cancel never saw it.
    let again = h.layout();
    assert!(find(&again, "Listbox").is_none());
}

#[test]
fn popup_paints_above_later_siblings() {
    let list = Rc::new(RefCell::new(PickList::new(OPTIONS)));
    let theme = Theme::default_dark();
    let mut h = form(&list, theme.clone(), false);
    let trigger = h.layout().children[0].bounds;
    h.dispatch(&down(trigger.center()));
    h.dispatch(&up(trigger.center()));
    let node = h.layout();
    let cancel = rect(&node, "Cancel");
    let row = rect(&node, "Apricot");
    // Left padding of the overlapped row: row fill, never label ink.
    let probe = row
        .intersection(&cancel)
        .map_or(Point::ZERO, |r| Point::new(r.x + 4., r.y + 3.));
    assert!(probe != Point::ZERO);
    let shot = h.render();
    let px = shot.pixel((probe.x * 2.) as u32, (probe.y * 2.) as u32);
    // Inside the popup the pixel is a listbox surface, never the primary button fill.
    let primary = theme.palette.accent;
    assert_ne!(px, primary);
    let surface = [
        theme.palette.surface_overlay,
        theme.palette.hover,
        theme.palette.selected,
    ];
    assert!(surface.contains(&px), "unexpected pixel {px:?}");
}

#[test]
fn outside_press_dismisses_and_escape_closes_only_the_dropdown() {
    let list = Rc::new(RefCell::new(PickList::new(OPTIONS)));
    let mut h = form(&list, Theme::default_light(), false);
    let trigger = h.layout().children[0].bounds;
    h.dispatch(&down(trigger.center()));
    h.dispatch(&up(trigger.center()));
    assert!(list.borrow().is_open());
    h.layout();
    h.dispatch(&key_ev(Key::Escape));
    assert!(!list.borrow().is_open());
    h.layout();
    h.dispatch(&down(trigger.center()));
    h.dispatch(&up(trigger.center()));
    assert!(list.borrow().is_open());
    h.layout();
    h.dispatch(&down(Point::new(310., 10.)));
    assert!(!list.borrow().is_open());
    assert_eq!(list.borrow().selected(), Some(0));
    assert_eq!(list.borrow_mut().take_changed(), None);
}

fn scrolling(
    list: &Rc<RefCell<PickList>>,
    theme: Theme,
    height: u32,
) -> HeadlessHost<Scrollable<Column>> {
    let layers = Rc::new(RefCell::new(LayerStack::new()));
    let taken = std::mem::replace(&mut *list.borrow_mut(), PickList::new(OPTIONS));
    *list.borrow_mut() = taken.with_layers(layers);
    list.borrow_mut()
        .set_viewport(Rect::new(0., 0., 320., 400.));
    let mut column = Column::new().with_gap(8.).push(Shared(list.clone()));
    for i in 0..12 {
        column = column.push(Button::new(format!("Row {i}")));
    }
    let mut host = HeadlessHost::new(Scrollable::new(column), theme, 320, height, 2., false);
    host.layout();
    host
}

#[test]
fn popup_escapes_a_scrollable_viewport() {
    let list = Rc::new(RefCell::new(PickList::new(OPTIONS)));
    // A short scroll viewport: the popup must extend past its bottom edge.
    let mut host = scrolling(&list, Theme::default_dark(), 90);
    let trigger = find(&host.layout(), "PickList").unwrap_or_default();
    host.dispatch(&down(trigger.center()));
    host.dispatch(&up(trigger.center()));
    assert!(list.borrow().is_open());
    let popup = list.borrow().overlay_bounds().unwrap_or_default();
    let viewport = host.viewport();
    assert!(
        popup.bottom() > viewport.bottom(),
        "popup {popup:?} vs viewport {viewport:?}"
    );
    // Painting is not clipped to the viewport either.
    let shot = host.render();
    let below = Point::new(popup.center().x, viewport.bottom() + 8.);
    let px = shot.pixel((below.x * 2.) as u32, (below.y * 2.) as u32);
    assert_ne!(
        px, host.theme.palette.bg,
        "popup missing below the viewport"
    );
    // Rows below the viewport edge are still clickable.
    let row = rect(&host.layout(), "Epsilon");
    assert!(row.y >= viewport.bottom());
    host.dispatch(&Event::PointerMove(row.center()));
    host.dispatch(&down(row.center()));
    host.dispatch(&up(row.center()));
    assert_eq!(list.borrow().selected(), Some(5));
    assert!(!list.borrow().is_open());
}

#[test]
fn outside_press_in_a_scrollable_dismisses_without_hitting_content() {
    let list = Rc::new(RefCell::new(PickList::new(OPTIONS)));
    let mut host = scrolling(&list, Theme::default_light(), 400);
    let trigger = find(&host.layout(), "PickList").unwrap_or_default();
    host.dispatch(&down(trigger.center()));
    host.dispatch(&up(trigger.center()));
    assert!(list.borrow().is_open());
    // Press on a button row that is not under the popup.
    let far = rect(&host.layout(), "Row 9");
    host.dispatch(&down(far.center()));
    host.dispatch(&up(far.center()));
    assert!(!list.borrow().is_open());
    assert_eq!(list.borrow_mut().take_changed(), None);
}

#[test]
fn four_mode_audit_of_open_dropdown() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let list = Rc::new(RefCell::new(PickList::new(OPTIONS)));
            let mut h = form(&list, theme.clone(), compact);
            let trigger = h.layout().children[0].bounds;
            assert!(h.audit().is_empty(), "closed: {:?}", h.audit());
            h.dispatch(&down(trigger.center()));
            h.dispatch(&up(trigger.center()));
            h.dispatch(&key_ev(Key::ArrowDown));
            assert!(list.borrow().is_open());
            let findings = h.audit();
            assert!(
                findings.is_empty(),
                "{:?} compact={compact}: {findings:?}",
                theme.mode
            );
        }
    }
}

#[test]
fn disabling_a_picker_after_typing_stops_its_timer_and_forgets_the_prefix() {
    let mut h = HeadlessHost::new(
        PickList::new(OPTIONS),
        Theme::default_dark(),
        220,
        88,
        2.,
        false,
    );
    h.focused = Some(h.widget.id());
    h.press_key(Key::Character('b'));
    assert_eq!(h.widget.selected(), Some(2));
    h.widget.set_disabled(true);
    h.step_tick(1100.);
    h.layout();
    assert!(!h.is_tick_armed());
    h.widget.set_disabled(false);
    h.press_key(Key::Character('a'));
    assert_eq!(h.widget.selected(), Some(0));
}
