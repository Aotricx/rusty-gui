//! Text that an application draws itself is selected with a finger like every other text.
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{
    clipboard::{Clipboard, SystemClipboard},
    input::CursorIcon,
    platform::{headless::HeadlessHost, portable::TouchFeel},
    text::{Selection, TextLayout, WrapMode, mark_color, mark_selection, word_range_at},
    *,
};

const LETTER: &str = "Dear reader,\n\nthe harbour opens at seven and the first boat leaves soon after. \
    Bring a coat, since the wind is cold until noon.\n\nSee you there.";
const SIZE: f32 = 16.;
const PAD: f32 = 16.;

/// A letter on paper, as an application might draw it. `rects` reports the ends by hand.
struct Letter {
    id: WidgetId,
    bounds: Rect,
    text: TextLayout,
    top: f32,
    selection: Selection,
    dragging: bool,
    rects: bool,
    ink: Option<Color>,
}
impl Letter {
    fn new(rects: bool) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            text: TextLayout::layout(LETTER, SIZE, FontWeight::Regular, WrapMode::Word, None),
            top: 0.,
            selection: Selection::caret(0),
            dragging: false,
            rects,
            ink: None,
        }
    }
    fn origin(&self) -> Point {
        Point::new(self.bounds.x + PAD, self.bounds.y + PAD - self.top)
    }
    fn at(&self, p: Point) -> usize {
        let o = self.origin();
        self.text.hit_test(Point::new(p.x - o.x, p.y - o.y)).byte
    }
    /// The middle of a word in the window.
    fn middle(&self, word: &str) -> Point {
        let start = LETTER.find(word).expect("a word of the letter");
        let (a, b) = (self.end(start), self.end(start + word.len()));
        Point::new((a.x + b.x) / 2., a.center().y)
    }
    /// A place in the text as a caret in the window.
    fn end(&self, byte: usize) -> Rect {
        let r = self.text.caret_rect(text::TextPosition::at(byte), 0.);
        let o = self.origin();
        Rect::new(r.x + o.x, r.y + o.y, 0., r.height)
    }
    fn selected(&self) -> &str {
        &LETTER[self.selection.range()]
    }
}
impl Widget for Letter {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, constraints: Constraints, _: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(900., 900.))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let width = Some(bounds.width - 2. * PAD);
        self.text = TextLayout::layout(LETTER, SIZE, FontWeight::Regular, WrapMode::Word, width);
        let mut node = LayoutNode::new(self.id, "Letter", WidgetRole::Control, bounds);
        node.contrast = Some(ContrastSample {
            fg: ctx.theme.palette.text,
            bg: ctx.theme.palette.bg,
            large_or_ui: false,
        });
        node.interactive = true;
        node
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let o = self.origin();
        if let Some(ink) = self.ink {
            mark_color(ink);
        }
        canvas.fill_rect(self.bounds, ctx.theme.palette.bg);
        for r in self.text.selection_rects(self.selection) {
            let r = Rect::new(r.x + o.x, r.y + o.y, r.width, r.height);
            canvas.fill_rect(r, ctx.theme.palette.accent_soft);
        }
        for (n, line) in self.text.lines.iter().enumerate() {
            let at = Point::new(o.x, o.y + line.bounds.y);
            canvas.draw_text_line(&self.text, n, at, ctx.theme.palette.text);
        }
        if self.selection.is_collapsed() {
            return;
        }
        if self.rects {
            let Selection { anchor, head, .. } = self.selection;
            mark_selection(self.end(anchor), self.end(head), self.bounds, false);
        } else {
            self.text.mark(self.selection, o, self.bounds, false);
        }
    }
    fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> EventResponse {
        let done = EventResponse {
            cursor: Some(CursorIcon::Text),
            ..EventResponse::HANDLED_REPAINT
        };
        match *event {
            Event::PointerDown { pos, .. } => {
                self.selection = Selection::caret(self.at(pos));
                self.dragging = true;
                EventResponse {
                    request_focus: true,
                    ..done
                }
            }
            Event::MultiClick { pos, count: 2, .. } => {
                let word = word_range_at(LETTER, self.at(pos));
                self.selection = Selection::new(word.start, word.end);
                done
            }
            Event::PointerMove(pos) => {
                if self.dragging {
                    self.selection = Selection::new(self.selection.anchor, self.at(pos));
                }
                done
            }
            Event::PointerUp { .. } => {
                self.dragging = false;
                done
            }
            Event::KeyDown {
                key: Key::Character('c'),
                modifiers,
                ..
            } if modifiers.ctrl || modifiers.meta => {
                let copied = SystemClipboard::new().write_text(self.selected());
                copied.expect("a place to copy to");
                done
            }
            // The application moved the page.
            Event::Tick { .. } => EventResponse::HANDLED_REPAINT,
            _ => EventResponse::IGNORED,
        }
    }
}

fn hold(f: &mut Finger<Letter>, word: &str) {
    let p = f.app.host.widget.middle(word);
    f.down(p.x, p.y);
    f.wait(40);
    f.up();
    f.wait(1);
}
/// Whether the menu lies at the selection, to a pixel.
fn boxed(f: &Finger<Letter>) -> bool {
    let w = &f.app.host.widget;
    let range = w.selection.range();
    let (a, b) = (w.end(range.start), w.end(range.end));
    let found = [1, 2, 3, 4].map(|n| f.app.touch_info(n));
    let wanted = if a.y == b.y {
        [a.x, a.y, b.x - a.x, a.height]
    } else {
        [w.bounds.x, a.y, w.bounds.width, b.bottom() - a.y]
    };
    found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1.)
}

#[test]
fn a_held_word_of_drawn_text_gets_handles_and_a_menu_to_copy() {
    for (feel, rects) in [(TouchFeel::Ios, false), (TouchFeel::Android, true)] {
        let mut f = Finger::new(Letter::new(rects), feel);
        assert_eq!(f.app.touch_info(0), 0., "nothing is selected yet");
        hold(&mut f, "harbour");
        assert_eq!(f.app.host.widget.selected(), "harbour");
        // 1 the menu and 8 a selection, without 4: nobody types into a letter.
        assert_eq!(f.app.touch_info(0), 9.);
        assert!(boxed(&f));
        // The handle at the end of the word goes to a later line.
        let range = f.app.host.widget.selection.range();
        let end = f.app.host.widget.end(range.end);
        let to = f.app.host.widget.middle("noon");
        f.down(end.x, end.bottom() + 4.);
        f.drag(to.x - end.x, to.y - end.center().y, 8);
        assert_eq!(f.app.touch_info(0) as i32 & 1, 0, "no menu on the way");
        f.up();
        f.wait(1);
        let longer = f.app.host.widget.selected().to_owned();
        assert!(longer.starts_with("harbour opens"), "{longer:?}");
        assert!(longer.contains("the wind is cold"), "{longer:?}");
        assert_eq!(f.app.touch_info(0), 9.);
        assert!(boxed(&f));
        // Copy, as the menu asks for it.
        f.app.event(24, 0., 0., 0., 0., 0);
        assert_eq!(f.app.copied(), longer.as_bytes());
    }
}

#[test]
fn an_application_with_its_own_theme_colors_the_handles() {
    let ink = Color::rgb(0xec, 0x48, 0x99);
    let seen = |f: &Finger<Letter>| {
        let argb = 0xffec_4899_u32.to_le_bytes();
        f.app.data().windows(4).any(|word| word == argb)
    };
    for feel in [TouchFeel::Ios, TouchFeel::Android] {
        let mut f = Finger::new(Letter::new(false), feel);
        hold(&mut f, "harbour");
        assert!(!seen(&f));
        f.change(|letter, _| {
            letter.ink = Some(ink);
            EventResponse::default()
        });
        assert!(seen(&f), "{feel:?}");
    }
}

#[test]
fn a_selection_that_is_scrolled_away_has_no_menu_until_it_is_back() {
    let mut f = Finger::new(Letter::new(false), TouchFeel::Ios);
    hold(&mut f, "harbour");
    for (top, menu) in [(400., 0), (0., 1)] {
        f.change(|letter, _| {
            letter.top = top;
            EventResponse::default()
        });
        assert_eq!(f.app.touch_info(0) as i32 & 1, menu, "scrolled by {top}");
    }
    assert!(boxed(&f));
}

#[test]
fn drawn_text_with_a_selection_looks_right_in_both_themes_and_sizes() {
    for (name, theme) in [
        ("light", Theme::default_light()),
        ("dark", Theme::default_dark()),
    ] {
        for (width, compact) in [(390, true), (900, false)] {
            let mut host =
                HeadlessHost::new(Letter::new(false), theme.clone(), width, 420, 2., compact);
            host.layout();
            let pos = host.widget.middle("harbour");
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            host.dispatch(&Event::MultiClick {
                pos,
                button,
                count: 2,
                modifiers,
            });
            assert_eq!(host.widget.selected(), "harbour");
            assert_eq!(host.audit(), [], "{name} {width}");
            let before = host.render();
            // Without a touch screen the ends change nothing in the picture.
            host.widget.rects = true;
            assert!(before.data == host.render().data, "{name} {width}");
            if let Ok(dir) = std::env::var("RUSTY_GUI_EVIDENCE") {
                let path = format!("{dir}/drawn-{name}-{width}.png");
                host.render_to_png(path).expect("a picture");
            }
        }
    }
}
