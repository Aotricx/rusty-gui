//! What a person with a touch screen on a laptop gets, in a window of ordinary widgets.
#![allow(clippy::expect_used)]
#[path = "common/hand.rs"]
mod hand;
use hand::Hand;
use rusty_gui::{event::TouchPhase, *};
use std::{cell::RefCell, rc::Rc};

type Log = Rc<RefCell<Vec<String>>>;

/// Named rows of 50 points, each of which says what is done to it.
struct Rows {
    id: WidgetId,
    names: Vec<String>,
    bounds: Rect,
    down: Option<String>,
    log: Log,
}
impl Rows {
    fn new(names: impl IntoIterator<Item = String>) -> (Self, Log) {
        let log = Log::default();
        let rows = Self {
            id: WidgetId::next(),
            names: names.into_iter().collect(),
            bounds: Rect::ZERO,
            down: None,
            log: log.clone(),
        };
        (rows, log)
    }
    fn forty() -> (Self, Log) {
        Self::new((0..40).map(|n| n.to_string()))
    }
    fn at(&self, p: Point) -> Option<String> {
        let row = ((p.y - self.bounds.y) / 50.).floor();
        let inside = p.x >= 0. && row >= 0.;
        inside.then(|| self.names.get(row as usize).cloned())?
    }
}
impl Widget for Rows {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(600., self.names.len() as f32 * 50.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let row = |(n, name): (usize, &String)| {
            let at = Rect::new(r.x, r.y + n as f32 * 50., r.width, 50.);
            let words = Semantics::new(AccessRole::Button).with_identifier(name);
            LayoutNode::new(self.id, name.clone(), WidgetRole::Control, at).with_semantics(words)
        };
        let rows = self.names.iter().enumerate().map(row).collect();
        LayoutNode::new(self.id, "Rows", WidgetRole::Container, r).with_children(rows)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerDown { pos, .. } => self.down = self.at(pos),
            Event::PointerUp { pos, .. } => {
                let down = self.down.take();
                if let Some(name) = self.at(pos).filter(|name| down.as_ref() == Some(name)) {
                    self.log.borrow_mut().push(format!("click {name}"));
                }
            }
            Event::ContextMenu { pos } => {
                let name = self.at(pos).unwrap_or_default();
                self.log.borrow_mut().push(format!("menu {name}"));
            }
            Event::Magnify { .. } => self.log.borrow_mut().push("pinch".into()),
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
fn list() -> (Hand<Scrollable<Rows>>, Log) {
    let (rows, log) = Rows::forty();
    (Hand::new(Scrollable::new(rows)), log)
}
fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

#[test]
fn a_finger_presses_scrolls_and_throws_a_list() {
    let (mut h, log) = list();
    h.tap(p(100., 120.));
    assert_eq!(log.take(), ["click 2"]);
    h.down(p(100., 300.));
    h.drag(0., -120., 5);
    let pulled = h.host.widget.state().offset_y;
    assert!((100.0..=120.).contains(&pulled), "{pulled}");
    h.up();
    h.wait(20);
    let thrown = h.host.widget.state().offset_y;
    assert!(thrown > pulled + 50., "it goes on: {thrown}");
    // A finger on it stops it and presses nothing.
    h.tap(p(100., 120.));
    let stopped = h.host.widget.state().offset_y;
    h.wait(60);
    assert_eq!(h.host.widget.state().offset_y, stopped);
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    assert!(!h.host.is_tick_armed(), "a window at rest asks for nothing");
}

#[test]
fn a_tap_goes_to_the_row_the_finger_came_down_on_or_to_none() {
    let names = |all: &[&str]| all.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let all = [
        (["News", "Ada", "Ben", "Cleo"], vec!["click Ben"]),
        (["Ada", "Cleo", "Dan", "Eve"], vec![]),
    ];
    for (then, clicks) in all {
        // A quick tap, and one that rested until the press showed.
        for frames in [1, 12] {
            let (rows, log) = Rows::new(names(&["Ada", "Ben", "Cleo", "Dan"]));
            let mut h = Hand::new(Scrollable::new(rows));
            h.down(p(100., 75.));
            h.wait(frames);
            h.host.widget.child.names = names(&then);
            h.host.layout();
            h.up();
            h.wait(6);
            assert_eq!(*log.borrow(), clicks, "{then:?} after {frames}");
        }
    }
}

#[test]
fn a_held_finger_opens_the_menu_once_and_clicks_nothing() {
    let (mut h, log) = list();
    h.down(p(100., 120.));
    h.wait(40);
    assert_eq!(*log.borrow(), ["menu 2"]);
    h.up();
    h.wait(6);
    assert_eq!(*log.borrow(), ["menu 2"]);
}

#[test]
fn two_fingers_pinch_and_click_nothing() {
    let (mut h, log) = list();
    h.down(p(200., 120.));
    h.finger(2, TouchPhase::Started, p(260., 120.));
    h.finger(2, TouchPhase::Moved, p(300., 120.));
    h.finger(2, TouchPhase::Ended, p(300., 120.));
    h.up();
    h.wait(6);
    assert_eq!(*log.borrow(), ["pinch"]);
}

#[test]
fn a_slider_and_a_split_follow_the_finger() {
    let mut h = Hand::new(Slider::new(0., 100., 50.));
    let middle = h.host.layout().bounds.center();
    h.down(middle);
    h.drag(120., 0., 6);
    assert!(h.host.widget.value() > 60., "{}", h.host.widget.value());
    h.up();

    let (left, _) = Rows::forty();
    let (right, _) = Rows::forty();
    let mut grid = PaneGrid::new(Scrollable::new(left));
    let first = grid.first_pane();
    grid.split(
        first,
        rusty_gui::layout_engine::Axis::Horizontal,
        Scrollable::new(right),
    )
    .expect("a second pane");
    let mut h = Hand::new(grid);
    let width = |h: &Hand<PaneGrid>| h.host.widget.pane_bounds(first).expect("shown").width;
    let before = width(&h);
    h.down(p(300., 200.));
    h.drag(100., 0., 6);
    h.up();
    let moved = width(&h) - before;
    assert!((85.0..=101.).contains(&moved), "{moved}");
}

/// Half a second is a long press, and this button wants to be held for longer.
#[test]
fn a_button_that_has_to_be_held_gets_the_finger_in_a_page_too() {
    let lock = DoorLock::new("Front door", LockState::Locked).with_size(GlanceSize::Large);
    let mut h = Hand::new(Scrollable::new(Column::new().push(lock)));
    let tree = h.host.accessibility_tree();
    let button = tree.find_by_name("Unlock").expect("the button");
    h.down(button.bounds.center());
    h.wait(90);
    let tree = h.host.accessibility_tree();
    assert!(tree.iter().any(|n| n.label.contains("Unlocking")));
}

#[test]
fn another_window_in_front_ends_what_the_finger_did() {
    let mut h = Hand::new(Slider::new(0., 100., 50.));
    let middle = h.host.layout().bounds.center();
    h.down(middle);
    h.drag(60., 0., 4);
    h.host.dispatch(&Event::FocusLost);
    let left = h.host.widget.value();
    h.host.dispatch(&Event::FocusGained);
    h.drag(60., 0., 4);
    h.up();
    assert_eq!(h.host.widget.value(), left);

    let (mut h, log) = list();
    h.down(p(100., 120.));
    h.host.dispatch(&Event::FocusLost);
    h.host.dispatch(&Event::FocusGained);
    h.wait(40);
    h.up();
    h.wait(6);
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
}

/// A flick, and the hand goes back to the mouse or trackpad.
#[test]
fn a_mouse_stops_what_a_finger_threw() {
    let wheel = |delta_y| Event::Scroll {
        pos: p(100., 200.),
        delta_x: 0.,
        delta_y,
        modifiers: Modifiers::default(),
    };
    let (mut h, log) = list();
    for by_wheel in [true, false] {
        h.down(p(100., 300.));
        h.drag(0., -120., 5);
        h.up();
        h.wait(3);
        if by_wheel {
            h.host.dispatch(&wheel(10.));
        } else {
            h.click(p(100., 120.));
            assert_eq!(log.take().len(), 1, "a click counts");
        }
        h.wait(30);
        let before = h.host.widget.state().offset_y;
        h.wait(30);
        assert_eq!(h.host.widget.state().offset_y, before);
    }
}

fn field() -> (Hand<ContextMenu<TextBox>>, f32, f32) {
    let field = TextBox::new().with_value("alpha beta gamma delta");
    let copy = MenuItem::action("copy", "Copy");
    let mut h = Hand::new(ContextMenu::new(field, [copy]));
    let node = h.host.layout();
    let area = node.content_bounds.unwrap_or(node.bounds);
    (h, area.x + 60., area.center().y)
}

#[test]
fn a_word_is_held_for_its_menu_and_its_ends_are_dragged() {
    let (mut h, x, y) = field();
    let selected = |h: &Hand<ContextMenu<TextBox>>| h.host.widget.child.selected_text().to_owned();
    h.down(p(x, y));
    h.wait(40);
    let word = selected(&h);
    assert!(["alpha", "beta"].contains(&word.as_str()), "{word:?}");
    assert!(!h.host.widget.is_open(), "not under the finger");
    h.up();
    assert!(h.host.widget.is_open());
    assert_eq!(selected(&h), word);
}

#[test]
fn the_end_of_a_selection_has_a_handle_until_a_mouse_comes() {
    let mut h = Hand::new(TextBox::new().with_value("alpha beta gamma delta"));
    let node = h.host.layout();
    let area = node.content_bounds.unwrap_or(node.bounds);
    h.down(p(area.x + 60., area.center().y));
    h.wait(40);
    h.up();
    let word = h.host.widget.selected_text().to_owned();
    let caret = |h: &Hand<TextBox>| {
        let context = h.host.context();
        h.host.widget.ime_cursor_rect(&context).expect("a caret")
    };
    // It hangs below the end, on its right.
    let knob = |h: &Hand<TextBox>| p(caret(h).x + 11., caret(h).bottom() + 11.);
    let accent = Theme::default_dark().palette.accent;
    let shown = |h: &mut Hand<TextBox>| {
        let at = knob(h);
        h.host.render().read_logical(at) == Some(accent)
    };
    assert!(shown(&mut h));
    h.down(knob(&h));
    h.drag(60., 0., 6);
    h.up();
    h.wait(1);
    let longer = h.host.widget.selected_text().to_owned();
    assert!(
        longer.starts_with(&word) && longer.len() > word.len(),
        "{longer:?}"
    );
    assert!(shown(&mut h));
    h.click(p(area.x + 20., area.center().y));
    assert!(!shown(&mut h));
}

/// A page with a panel over it.
struct Over<T> {
    page: Rows,
    panel: T,
}
impl<T: Widget> Widget for Over<T> {
    fn id(&self) -> WidgetId {
        self.page.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(600., 400.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let parts = vec![self.page.layout(r, ctx), self.panel.layout(r, ctx)];
        LayoutNode::new(self.page.id, "Over", WidgetRole::Container, r).with_children(parts)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.page.paint(c, ctx);
        self.panel.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.panel.handle_event(e, ctx);
        if response.handled {
            return response;
        }
        response.merge(self.page.handle_event(e, ctx))
    }
}

#[test]
fn a_dialog_that_closes_under_the_finger_presses_nothing_below_it() {
    let (page, log) = Rows::forty();
    let mut panel = Dialog::new("Signing in").with_body("One moment.");
    panel.open();
    let mut h = Hand::new(Over { page, panel });
    // The sign-in finishes while the finger is down.
    for frames in [1, 12] {
        h.host.widget.panel.open();
        h.host.layout();
        h.down(p(300., 200.));
        h.wait(frames);
        h.host.widget.panel.close();
        h.host.layout();
        h.up();
        h.wait(6);
        assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    }
    // The next tap is for the page.
    h.tap(p(300., 75.));
    assert_eq!(*log.borrow(), ["click 1"]);
}

#[test]
fn a_finger_pulls_a_sheet_out_by_its_head() {
    let (page, log) = Rows::forty();
    let mut panel = Sheet::new("Details", SheetSide::Bottom).with_body("Shared with Ada.");
    panel.open();
    let mut h = Hand::new(Over { page, panel });
    let sheet = h.host.layout().children[1].bounds;
    h.down(p(300., sheet.y + 12.));
    h.drag(0., sheet.height * 0.7, 20);
    h.up();
    h.wait(60);
    assert!(!h.host.widget.panel.is_open());
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
}

#[test]
fn an_open_menu_covers_the_handles_and_gets_the_taps() {
    let field = TextBox::new().with_value("The train leaves at half past nine");
    let items = [
        MenuItem::action("cut", "Cut"),
        MenuItem::action("copy", "Copy"),
    ];
    let mut h = Hand::new(ContextMenu::new(field, items));
    let area = h.host.layout().bounds;
    h.down(p(area.x + 60., area.center().y));
    h.wait(40);
    h.up();
    h.wait(30);
    let context = h.host.context();
    let caret = h.host.widget.ime_cursor_rect(&context).expect("a caret");
    let knob = p(caret.x + 11., caret.bottom() + 11.);
    let accent = Some(Theme::default_dark().palette.accent);
    assert_ne!(h.host.render().read_logical(knob), accent, "over the menu");
    h.tap(knob);
    assert_eq!(h.host.widget.take_action().as_deref(), Some("cut"));
    h.wait(30);
    assert_eq!(h.host.render().read_logical(knob), accent, "back again");
}

/// A game takes every finger, or one that goes sideways. From then on it hears of its fingers, each to its
/// end, and of no pointer when a second one joins.
#[test]
fn who_takes_the_fingers_hears_of_them_only() {
    struct Game {
        id: WidgetId,
        at_once: bool,
        heard: Vec<String>,
    }
    impl Widget for Game {
        fn id(&self) -> WidgetId {
            self.id
        }
        fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
            c.constrain(Size::new(600., 400.))
        }
        fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
            LayoutNode::new(self.id(), "Game", WidgetRole::Control, r)
        }
        fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
        fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
            match e {
                Event::Tick { .. } => EventResponse::IGNORED,
                Event::Touch { id, phase, pos } => {
                    self.heard.push(format!("{id} {phase:?}"));
                    EventResponse {
                        handled: self.at_once || pos.x > 220.,
                        ..EventResponse::IGNORED
                    }
                }
                other => {
                    self.heard.push(format!("{other:?}"));
                    EventResponse::IGNORED
                }
            }
        }
    }
    for at_once in [true, false] {
        let mut hand = Hand::new(Game {
            id: WidgetId::next(),
            at_once,
            heard: vec![],
        });
        hand.down(Point::new(200., 100.));
        hand.finger(1, TouchPhase::Moved, Point::new(230., 101.));
        hand.finger(2, TouchPhase::Started, Point::new(300., 200.));
        hand.finger(2, TouchPhase::Moved, Point::new(310., 200.));
        hand.finger(1, TouchPhase::Ended, Point::new(230., 101.));
        hand.finger(2, TouchPhase::Ended, Point::new(310., 200.));
        let heard = &hand.host.widget.heard;
        let (fingers, pointer): (Vec<_>, Vec<_>) =
            (heard.iter()).partition(|e| e.starts_with(['1', '2']));
        let all = [
            "1 Started",
            "1 Moved",
            "2 Started",
            "2 Moved",
            "1 Ended",
            "2 Ended",
        ];
        assert_eq!(fingers, all, "at once: {at_once}");
        // Before it was taken, the finger was a press like any other, which is called off.
        assert_eq!(pointer.is_empty(), at_once, "{heard:?}");
        let joined = heard.iter().position(|e| e == "2 Started");
        assert!(joined.is_some_and(|at| heard[at..].len() == 4), "{heard:?}");
    }
}
