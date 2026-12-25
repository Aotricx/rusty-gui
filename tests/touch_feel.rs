//! What a finger does on a phone, through the surface that iOS and Android share.
#![allow(clippy::expect_used)]
use rusty_gui::{
    platform::portable::{PortableHost, TouchFeel},
    *,
};
use std::{cell::RefCell, rc::Rc};

/// A finger with a clock.
struct Finger<W: Widget> {
    app: PortableHost<W>,
    now: f64,
    at: (f32, f32),
}
impl<W: Widget> Finger<W> {
    fn new(widget: W, feel: TouchFeel) -> Self {
        let mut app = PortableHost::new(widget, Theme::default_dark()).with_touch_feel(feel);
        app.resize(390., 600., 3., true);
        app.frame();
        Self {
            app,
            now: 1000.,
            at: (0., 0.),
        }
    }
    fn down(&mut self, x: f32, y: f32) -> i32 {
        self.at = (x, y);
        self.app.touch(1, 0, x, y, self.now)
    }
    /// Moves in steps of one frame.
    fn drag(&mut self, dx: f32, dy: f32, frames: u16) {
        for _ in 0..frames {
            self.at.0 += dx / f32::from(frames);
            self.at.1 += dy / f32::from(frames);
            self.wait(1);
            self.app.touch(1, 1, self.at.0, self.at.1, self.now);
        }
        self.app.frame();
    }
    fn up(&mut self) -> i32 {
        let flags = self.app.touch(1, 2, self.at.0, self.at.1, self.now);
        self.app.frame();
        flags
    }
    fn wait(&mut self, frames: u16) {
        for _ in 0..frames {
            self.now += 16.;
            self.app.event(0, 0., 0., 16., 0., 0);
            self.app.frame();
        }
    }
    fn tap(&mut self, x: f32, y: f32) {
        self.down(x, y);
        self.wait(2);
        self.up();
    }
    /// Until nothing moves, and how long that took.
    fn settle(&mut self) -> u16 {
        for n in 0..600 {
            let more = self.app.event(0, 0., 0., 16., 0., 0) & 4;
            self.app.frame();
            if more == 0 {
                return n;
            }
        }
        panic!("it never stands still");
    }
    /// The words that are drawn, with where they start.
    fn words(&self) -> Vec<(String, f32, f32)> {
        let data = self.app.data();
        let word = |at: usize| data[at..at + 4].try_into().expect("four bytes");
        let (mut all, mut at) = (vec![], 4);
        while at < data.len() {
            if u32::from_le_bytes(word(at)) == 3 {
                let len = u32::from_le_bytes(word(at + 88)) as usize;
                let text = String::from_utf8_lossy(&data[at + 96..at + 96 + len]).into_owned();
                let [x, y] = [24, 28].map(|o| f32::from_le_bytes(word(at + o)));
                all.push((text, x, y));
            }
            at += u32::from_le_bytes(word(at + 4)) as usize;
        }
        all
    }
    fn place(&self, text: &str) -> Option<f32> {
        self.words().iter().find(|w| w.0 == text).map(|w| w.2)
    }
}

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
fn rows(feel: TouchFeel) -> (Finger<Scrollable<Rows>>, Log) {
    let log = Log::default();
    let rows = Rows {
        id: WidgetId::next(),
        log: log.clone(),
        bounds: Rect::ZERO,
        down: None,
    };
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
        assert_eq!(f.settle(), 0, "{feel:?} asks for no more frames");
    }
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
