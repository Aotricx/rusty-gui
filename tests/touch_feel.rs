//! What a finger does on a phone, through the surface that iOS and Android share.
#![allow(clippy::expect_used)]
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{platform::portable::TouchFeel, *};
use std::{cell::RefCell, rc::Rc};

/// A widget at the top of a page that is longer than the screen.
struct Tall<W>(W);
impl<W: Widget> Widget for Tall<W> {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(390., 2000.))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let child = self.0.layout(Rect::new(r.x, r.y, r.width, 44.), c);
        LayoutNode::new(WidgetId::next(), "Tall", WidgetRole::Container, r)
            .with_children(vec![child])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
}

type Log = Rc<RefCell<Vec<String>>>;
/// Forty rows, each of which says when it is clicked or held.
struct Rows {
    id: WidgetId,
    log: Log,
    bounds: Rect,
    down: Option<usize>,
}
impl Widget for Rows {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(390., 2000.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, "Rows", WidgetRole::Container, r)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        // A field clips its text, and what is in it does the same again.
        let field = Rect::new(200., self.bounds.y + 100., 80., 30.);
        c.push_clip(field);
        c.push_clip(field);
        c.fill_rect(field, ctx.theme.palette.surface);
        c.pop_clip();
        c.pop_clip();
        for n in 0..40 {
            let at = Point::new(10., self.bounds.y + n as f32 * 50.);
            let color = ctx.theme.palette.text;
            c.draw_text(&format!("row {n}"), at, 14., FontWeight::Regular, color);
        }
    }
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        let row = |p: Point| ((p.y - self.bounds.y) / 50.) as usize;
        let say = |what: &str, p| self.log.borrow_mut().push(format!("{what} {}", row(p)));
        match *e {
            Event::PointerDown { pos, .. } => {
                say("down", pos);
                self.down = Some(row(pos));
            }
            Event::PointerUp { pos, .. } => {
                if pos.x >= 0. && self.down == Some(row(pos)) {
                    say("click", pos);
                }
                self.down = None;
            }
            Event::ContextMenu { pos } => say("menu", pos),
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
fn forty() -> (Rows, Log) {
    let log = Log::default();
    let rows = Rows {
        id: WidgetId::next(),
        log: log.clone(),
        bounds: Rect::ZERO,
        down: None,
    };
    (rows, log)
}
fn rows(feel: TouchFeel) -> (Finger<Scrollable<Rows>>, Log) {
    let (rows, log) = forty();
    (Finger::new(Scrollable::new(rows), feel), log)
}
const BOTH: [TouchFeel; 2] = [TouchFeel::Ios, TouchFeel::Android];

#[test]
fn a_tap_clicks_once_and_a_swipe_never_does() {
    for feel in BOTH {
        let (mut f, log) = rows(feel);
        f.tap(100., 120.);
        f.settle();
        assert_eq!(log.take(), ["down 2", "click 2"], "{feel:?}");
        f.down(100., 420.);
        f.drag(0., -100., 6);
        f.wait(4);
        f.up();
        assert!(
            !log.take().iter().any(|l| l.starts_with("click")),
            "{feel:?}"
        );
        let moved = f.app.host.widget.state().offset_y;
        assert!((85.0..=100.).contains(&moved), "{feel:?} moved {moved}");
    }
}

/// One small button in an empty page.
struct Dot {
    id: WidgetId,
    clicks: Rc<RefCell<u32>>,
}
impl Widget for Dot {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(390., 600.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        let mut dot = LayoutNode::new(self.id, "Dot", WidgetRole::Container, DOT);
        dot.interactive = true;
        LayoutNode::new(WidgetId::next(), "Page", WidgetRole::Container, r).with_children(vec![dot])
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerUp { pos, .. } if DOT.contains(pos) => {
                *self.clicks.borrow_mut() += 1;
                EventResponse::HANDLED_REPAINT
            }
            Event::PointerDown { pos, .. } if DOT.contains(pos) => EventResponse::HANDLED_REPAINT,
            _ => EventResponse::IGNORED,
        }
    }
}
const DOT: Rect = Rect {
    x: 100.,
    y: 100.,
    width: 24.,
    height: 24.,
};

#[test]
fn a_finger_reaches_a_small_button_on_a_phone_and_on_a_tablet() {
    for (width, compact) in [(390., true), (1180., false)] {
        let clicks = Rc::new(RefCell::new(0));
        let dot = Dot {
            id: WidgetId::next(),
            clicks: clicks.clone(),
        };
        let mut f = Finger::new(dot, TouchFeel::Ios);
        f.app.resize(width, 600., 2., compact);
        f.tap(131., 112.);
        f.settle();
        assert_eq!(*clicks.borrow(), 1, "beside it, {width} wide");
        f.tap(160., 112.);
        f.settle();
        assert_eq!(*clicks.borrow(), 1, "far from it, {width} wide");
    }
}

#[test]
fn a_thrown_list_goes_on_slows_down_and_a_touch_only_stops_it() {
    for feel in BOTH {
        let (mut f, log) = rows(feel);
        f.down(100., 500.);
        f.drag(0., -160., 8);
        f.up();
        let let_go = f.app.host.widget.state().offset_y;
        f.wait(6);
        let near = f.app.host.widget.state().offset_y;
        assert!(near > let_go + 60., "{feel:?} goes on: {let_go} {near}");
        log.take();
        f.tap(100., 300.);
        let stopped = f.app.host.widget.state().offset_y;
        f.wait(20);
        assert_eq!(f.app.host.widget.state().offset_y, stopped, "{feel:?}");
        assert!(log.take().is_empty(), "{feel:?} clicks nothing");
        // The scroll bar stays a moment and fades. Then nothing asks for frames.
        f.settle();
        assert_eq!(f.settle(), 0, "{feel:?} asks for no more frames");
    }
}

/// The end of a throw and of a spring is slower than anybody sees. A tap was lost in it.
#[test]
fn a_list_that_looks_still_takes_a_tap() {
    for feel in BOTH {
        for past_the_end in [false, true] {
            let (mut f, log) = rows(feel);
            f.down(100., 300.);
            let far = if past_the_end { 200. } else { -120. };
            f.drag(0., far, 8);
            if past_the_end {
                f.wait(8);
            }
            f.up();
            let place = |f: &Finger<Scrollable<Rows>>| {
                f.place("row 5").unwrap_or(0.) - f.app.host.widget.state().offset_y
            };
            let mut was = place(&f);
            let looks_still = (0..200).any(|_| {
                f.wait(3);
                let now = place(&f);
                (std::mem::replace(&mut was, now) - now).abs() < 1.
            });
            assert!(looks_still, "{feel:?} {past_the_end} never slows down");
            assert_eq!(
                f.app.event(0, 0., 0., 0., 0., 0) & 4,
                4,
                "{feel:?} moves on"
            );
            log.take();
            f.tap(100., 300.);
            f.settle();
            let log = log.take();
            let clicked = log.iter().any(|l| l.starts_with("click"));
            assert!(clicked, "{feel:?} {past_the_end} {log:?}");
        }
    }
}

/// A list that asks for one frame after the other would empty the battery of a phone.
#[test]
fn whatever_a_finger_did_the_list_comes_to_rest() {
    // How far the finger went, in how many frames, and when another one catches the list.
    let moves = [(-400., 2), (-120., 8), (-3., 1), (120., 8), (400., 2)];
    for feel in BOTH {
        for (far, frames) in moves {
            for caught in [None, Some(1), Some(6), Some(30)] {
                // It is let go, thrown again, or the system takes the finger away.
                for end in ["lifts", "throws", "is taken"] {
                    let (mut f, _) = rows(feel);
                    f.down(100., 300.);
                    f.drag(0., far, frames);
                    f.up();
                    if let Some(after) = caught {
                        f.wait(after);
                        f.down(100., 300.);
                        if end != "lifts" {
                            f.drag(0., far, 3);
                        }
                        let phase = if end == "is taken" { 3 } else { 2 };
                        f.app.touch(1, phase, f.at.0, f.at.1, f.now);
                        f.app.frame();
                    }
                    // Fails by itself when frames are still asked for after ten seconds.
                    let took = f.settle();
                    f.wait(1);
                    let more = f.app.event(0, 0., 0., 16., 0., 0) & 4;
                    assert_eq!(
                        more, 0,
                        "{feel:?} {far} {caught:?} {end}: again after {took}"
                    );
                }
            }
        }
    }
}

/// A list with one row of buttons under it, as the tabs of an app.
struct Tabbed(Scrollable<Rows>, Rows);
impl Widget for Tabbed {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let tabs = Rect::new(r.x, r.bottom() - 50., r.width, 50.);
        let list = Rect::new(r.x, r.y, r.width, r.height - 50.);
        let children = vec![self.0.layout(list, c), self.1.layout(tabs, c)];
        LayoutNode::new(WidgetId::next(), "Tabbed", WidgetRole::Container, r)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match e.pointer_position() {
            Some(p) if self.1.bounds.contains(p) => self.1.handle_event(e, ctx),
            _ => self.0.handle_event(e, ctx),
        }
    }
}

#[test]
fn a_tab_beside_a_list_that_still_moves_takes_the_tap() {
    for feel in BOTH {
        let ((list, log), (tabs, tapped)) = (forty(), forty());
        let mut f = Finger::new(Tabbed(Scrollable::new(list), tabs), feel);
        f.down(100., 500.);
        f.drag(0., -160., 8);
        f.up();
        f.wait(6);
        log.take();
        f.tap(100., f.app.host.widget.1.bounds.y + 20.);
        f.wait(20);
        assert_eq!(tapped.take(), ["down 0", "click 0"], "{feel:?}");
        assert!(log.take().is_empty(), "{feel:?}");
        // Also while the end of the list springs back.
        f.settle();
        f.down(100., 200.);
        f.drag(0., 500., 4);
        f.drag(0., 100., 1);
        f.up();
        f.wait(1);
        f.tap(100., f.app.host.widget.1.bounds.y + 20.);
        f.wait(20);
        assert_eq!(tapped.take(), ["down 0", "click 0"], "{feel:?}");
    }
}

#[test]
fn a_button_looks_as_before_once_the_finger_is_gone() {
    let mut f = Finger::new(Scrollable::new(Button::new("Play")), TouchFeel::Android);
    f.tap(20., 20.);
    f.settle();
    let after = f.app.data().to_vec();
    f.app.event(1, 380., 500., 0., 0., 0);
    f.app.event(1, -1., -1., 0., 0., 0);
    f.app.resize(390., 600., 3., true);
    f.app.frame();
    assert!(f.app.host.widget.child.was_clicked());
    assert_eq!(f.app.data(), after);
}

/// "Ben" and "Ben, asks" are one and the same.
fn person(name: &str) -> &str {
    name.split(',').next().unwrap_or_default()
}
/// A list that other people change while a finger is on it.
struct Queue {
    id: WidgetId,
    rows: Vec<&'static str>,
    /// Whether each row says which one it is, so that it may change its words.
    keyed: bool,
    down: Option<&'static str>,
    log: Log,
}
impl Queue {
    fn at(&self, p: Point) -> Option<&'static str> {
        let row = (p.x >= 0. && p.y >= 0.).then_some((p.y / 50.) as usize)?;
        self.rows.get(row).copied()
    }
}
impl Widget for Queue {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(390., 2000.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        let row = |(n, name): (usize, &&str)| {
            let at = Rect::new(r.x, r.y + n as f32 * 50., r.width, 50.);
            let mut words = Semantics::new(AccessRole::Button).named(*name);
            if self.keyed {
                words = words.with_identifier(person(name));
            }
            LayoutNode::new(self.id, *name, WidgetRole::Control, at).with_semantics(words)
        };
        let rows = self.rows.iter().enumerate().map(row).collect();
        LayoutNode::new(self.id, "Queue", WidgetRole::Container, r).with_children(rows)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerDown { pos, .. } => self.down = self.at(pos),
            Event::PointerUp { pos, .. } => {
                let down = self.down.take();
                let up = self
                    .at(pos)
                    .filter(|up| down.map(person) == Some(person(up)));
                if let Some(name) = up {
                    self.log.borrow_mut().push(format!("click {name}"));
                }
            }
            Event::ContextMenu { pos } => {
                let name = self.at(pos).unwrap_or("nothing");
                self.log.borrow_mut().push(format!("menu {name}"));
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
/// A finger on "Ben", the second row, while the list becomes `then` after `before` frames.
fn on_ben(
    feel: TouchFeel,
    keyed: bool,
    before: u16,
    then: &[&'static str],
) -> (Finger<Scrollable<Queue>>, Log) {
    let log = Log::default();
    let queue = Queue {
        id: WidgetId::next(),
        rows: vec!["Ada", "Ben", "Cleo", "Dan"],
        keyed,
        down: None,
        log: log.clone(),
    };
    let mut f = Finger::new(Scrollable::new(queue), feel);
    f.down(100., 75.);
    f.wait(before);
    f.change(|list, _| {
        list.child.rows = then.to_vec();
        EventResponse::HANDLED_REPAINT
    });
    (f, log)
}

#[test]
fn a_tap_goes_to_the_row_the_finger_came_down_on() {
    let all: [(&str, bool, &[&'static str], &[&str]); 4] = [
        (
            "moved",
            false,
            &["Dan", "Ada", "Ben", "Cleo"],
            &["click Ben"],
        ),
        ("gone", true, &["Ada", "Cleo", "Dan"], &[]),
        (
            "other words",
            false,
            &["Ada", "Ben, asks", "Cleo"],
            &["click Ben, asks"],
        ),
        (
            "moved, other words",
            true,
            &["Ben, asks", "Ada", "Cleo"],
            &["click Ben, asks"],
        ),
    ];
    for feel in BOTH {
        // A quick tap, and one that rested until the press showed.
        for before in [1, 12] {
            for (what, keyed, then, clicks) in all {
                let (mut f, log) = on_ben(feel, keyed, before, then);
                f.up();
                f.settle();
                assert_eq!(*log.borrow(), clicks, "{what}, {feel:?}, after {before}");
            }
        }
    }
}

#[test]
fn a_held_finger_opens_the_menu_of_the_row_it_came_down_on() {
    for (then, menu) in [
        (&["Dan", "Ada", "Ben"][..], &["menu Ben"][..]),
        (&["Ada", "Cleo", "Dan"], &[]),
    ] {
        let (mut f, log) = on_ben(TouchFeel::Ios, true, 1, then);
        f.wait(40);
        f.up();
        f.settle();
        assert_eq!(*log.borrow(), menu, "{then:?}");
    }
}

/// One of two buttons that are called the same: that of a dialog, and that of the page behind it.
struct Delete {
    dialog: Option<WidgetId>,
    page: WidgetId,
    log: Log,
}
const IN_DIALOG: Rect = Rect {
    x: 100.,
    y: 300.,
    width: 100.,
    height: 44.,
};
const ON_PAGE: Rect = Rect {
    x: 200.,
    y: 50.,
    width: 100.,
    height: 44.,
};
impl Widget for Delete {
    fn id(&self) -> WidgetId {
        self.page
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(390., 2000.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        let (id, at) = self
            .dialog
            .map_or((self.page, ON_PAGE), |id| (id, IN_DIALOG));
        let button = LayoutNode::new(id, "Delete", WidgetRole::Control, at);
        LayoutNode::new(WidgetId::next(), "Page", WidgetRole::Container, r)
            .with_children(vec![button])
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        let Event::PointerDown { pos, .. } = *e else {
            return EventResponse::IGNORED;
        };
        self.log.borrow_mut().push(format!("{},{}", pos.x, pos.y));
        EventResponse::HANDLED_REPAINT
    }
}

#[test]
fn a_tap_on_a_button_that_is_gone_presses_no_other_of_its_name() {
    let log = Log::default();
    let page = Delete {
        dialog: Some(WidgetId::next()),
        page: WidgetId::next(),
        log: log.clone(),
    };
    let mut f = Finger::new(Scrollable::new(page), TouchFeel::Ios);
    let at = IN_DIALOG.center();
    f.down(at.x, at.y);
    f.change(|page, _| {
        page.child.dialog = None;
        EventResponse::HANDLED_REPAINT
    });
    f.up();
    f.settle();
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
}

#[test]
fn content_pulled_past_its_end_gives_way_and_comes_back() {
    for feel in BOTH {
        let (mut f, _) = rows(feel);
        let rest = f.place("row 1").expect("drawn");
        f.down(100., 100.);
        f.drag(0., 200., 10);
        let pulled = f.place("row 1").expect("drawn");
        assert!(
            pulled > rest + 2. && pulled < rest + 190.,
            "{feel:?} {pulled}"
        );
        assert!(f.words().len() > 5, "{feel:?} still shows the rows");
        f.up();
        f.settle();
        assert_eq!(f.place("row 1"), Some(rest), "{feel:?}");
    }
}

#[test]
fn a_held_finger_opens_the_menu_and_does_not_click() {
    let (mut f, log) = rows(TouchFeel::Ios);
    f.down(100., 120.);
    f.wait(40);
    f.up();
    f.settle();
    let log = log.take();
    assert!(log.contains(&"menu 2".to_owned()), "{log:?}");
    assert!(!log.contains(&"click 2".to_owned()), "{log:?}");
}

#[test]
fn a_slider_in_a_list_follows_a_finger_along_it_and_lets_the_list_scroll_across_it() {
    let value = |f: &Finger<Scrollable<Tall<Slider>>>| {
        let json = String::from_utf8_lossy(f.app.access()).into_owned();
        let now = json.split("\"now\":").nth(1).expect("a slider");
        now.split(',')
            .next()
            .expect("a number")
            .parse::<f32>()
            .expect("a number")
    };
    let mut f = Finger::new(
        Scrollable::new(Tall(Slider::new(0., 100., 50.))),
        TouchFeel::Ios,
    );
    f.down(200., 22.);
    f.drag(100., 0., 6);
    f.up();
    assert!(value(&f) > 60., "{}", value(&f));
    let before = value(&f);
    f.down(200., 22.);
    f.drag(0., -35., 6);
    f.wait(4);
    f.up();
    assert_eq!(value(&f), before);
    assert!(f.app.host.widget.state().offset_y > 20.);
}

#[test]
fn a_word_is_selected_by_holding_it_and_its_ends_can_be_dragged() {
    let field = TextBox::new().with_value("alpha beta gamma delta");
    let mut f = Finger::new(field, TouchFeel::Android);
    let node = f.app.host.layout();
    let y = node.content_bounds.unwrap_or(node.bounds).center().y;
    let x = node.content_bounds.unwrap_or(node.bounds).x + 60.;
    f.down(x, y);
    f.wait(40);
    f.up();
    f.wait(1);
    let selected = |f: &Finger<TextBox>| f.app.host.widget.selected_text().to_owned();
    let word = selected(&f);
    assert!(["alpha", "beta"].contains(&word.as_str()), "{word:?}");
    assert_eq!(
        f.app.touch_info(0),
        13.,
        "a menu for selected text that can be typed in"
    );
    // The knob of the later end hangs below it, on its right.
    let (right, bottom) = (
        f.app.touch_info(1) + f.app.touch_info(3),
        f.app.touch_info(2) + f.app.touch_info(4),
    );
    f.down(right + 11., bottom + 11.);
    f.drag(60., 0., 6);
    assert_eq!(
        f.app.touch_info(0) as i32 & 1,
        0,
        "no menu while it is dragged"
    );
    f.up();
    f.wait(1);
    let longer = selected(&f);
    assert!(
        longer.starts_with(&word) && longer.len() > word.len(),
        "{longer:?}"
    );
    assert_eq!(f.app.touch_info(0) as i32 & 1, 1);
}

#[test]
fn on_an_iphone_a_held_finger_moves_the_caret_under_a_magnifier() {
    let field = TextBox::new().with_value("alpha beta gamma delta");
    let mut f = Finger::new(field, TouchFeel::Ios);
    let node = f.app.host.layout();
    let y = node.content_bounds.unwrap_or(node.bounds).center().y;
    f.down(60., y);
    f.wait(40);
    assert_eq!(f.app.touch_info(0) as i32 & 2, 2, "magnifier");
    let before = f.app.document().expect("typed in").1;
    f.drag(60., 0., 6);
    let after = f.app.document().expect("typed in").1;
    assert!(after.start > before.start && after.is_empty(), "{after:?}");
    f.up();
    assert_eq!(f.app.touch_info(0), 5., "then the menu to paste");
}

/// In an empty field there is no place to take the caret to.
#[test]
fn on_android_the_caret_gets_a_handle_only_where_there_is_text() {
    for text in ["alpha", ""] {
        let mut f = Finger::new(TextBox::new().with_value(text), TouchFeel::Android);
        let node = f.app.host.layout();
        let y = node.content_bounds.unwrap_or(node.bounds).center().y;
        // The tip of the handle is a spot of 10 by 10.
        let side = 10f32.to_le_bytes();
        let handles = |f: &Finger<TextBox>| {
            let words: Vec<_> = f.app.data().chunks_exact(4).collect();
            words.windows(2).any(|w| w[0] == side && w[1] == side)
        };
        assert!(!handles(&f));
        f.tap(60., y);
        f.wait(3);
        assert!(f.app.caret().is_some());
        assert_eq!(handles(&f), !text.is_empty(), "{text:?}");
    }
}

/// The first tap only brings the keyboard. The next one at the same place asks to paste.
#[test]
fn on_an_iphone_the_tap_that_opens_the_keyboard_opens_no_menu() {
    let field = TextBox::new().with_value("alpha");
    let mut f = Finger::new(field, TouchFeel::Ios);
    let node = f.app.host.layout();
    let y = node.content_bounds.unwrap_or(node.bounds).center().y;
    let menu = |f: &mut Finger<TextBox>| {
        f.wait(40);
        f.tap(300., y);
        f.wait(3);
        f.app.touch_info(0) as i32 & 1
    };
    assert_eq!([menu(&mut f), menu(&mut f)], [0, 1]);
    for web in [true, false] {
        for up in [true, false] {
            if web {
                let height = if up { 300. } else { 600. };
                f.app.resize(390., height, 3., true);
            } else {
                f.app.insets(Insets::ZERO, if up { 300. } else { 0. });
            }
        }
        assert_eq!([menu(&mut f), menu(&mut f)], [0, 1], "website {web}");
    }
}

#[test]
fn two_taps_between_words_select_a_word_and_not_the_space() {
    let mut f = Finger::new(
        TextEditor::new().with_value("alpha    beta"),
        TouchFeel::Ios,
    );
    let node = f.app.host.layout();
    let area = node.content_bounds.unwrap_or(node.bounds);
    f.tap(area.x + 40., area.y + 10.);
    f.app.event(34, 7., 7., 0., 0., 0);
    f.app.frame();
    let space = f.app.caret().expect("a caret").x;
    f.wait(40);
    for _ in 0..2 {
        f.tap(space, area.y + 10.);
        f.wait(3);
    }
    f.wait(2);
    let (text, range) = f.app.document().expect("typed in");
    assert_eq!(&text[range], "alpha");
}

#[test]
fn a_switch_and_the_end_of_a_slider_are_felt() {
    use rusty_gui::platform::portable::set_requests;
    thread_local!(static FELT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
    set_requests(Some(|_, what, _, _, _, _| {
        FELT.set(FELT.get() + u32::from(what == 11));
    }));
    let mut f = Finger::new(Switch::new("Sounds"), TouchFeel::Ios);
    f.down(20., 20.);
    assert_eq!(FELT.get(), 0);
    f.up();
    assert_eq!(FELT.take(), 1);

    let slider = Slider::new(0., 100., 50.);
    let mut f = Finger::new(Tall(slider), TouchFeel::Ios);
    f.down(195., 22.);
    f.drag(80., 0., 10);
    assert_eq!(FELT.get(), 0, "not on the way");
    f.drag(200., 0., 10);
    f.up();
    set_requests(None);
    assert_eq!(FELT.take(), 1, "once at the end");
}
