//! A real widget that plays in a scene. It gets real events, and is painted at any size.
use super::{picture::Picture, stage::Subject};
use rusty_gui::{Pixmap, platform::headless::HeadlessHost, prelude::*};

/// The card below an actor: how far it reaches around the widget, and how round it is.
#[derive(Debug, Clone, Copy)]
pub struct Card {
    /// Beside it, and above and below.
    pub room: (f32, f32),
    pub round: f32,
    pub color: Option<Color>,
}

pub struct Actor<W: Widget> {
    pub host: HeadlessHost<W>,
    /// Free room around the widget for what it casts and opens.
    around: f32,
    card: Option<Card>,
}
impl<W: Widget> Actor<W> {
    pub fn new(widget: W, theme: &Theme, w: f32, h: f32) -> Self {
        Self::with_room(widget, theme, w, h, 110.)
    }
    pub fn with_room(widget: W, theme: &Theme, w: f32, h: f32, around: f32) -> Self {
        let long = |v: f32| (v + 2. * around).ceil() as u32;
        let mut host = HeadlessHost::new(widget, theme.clone(), long(w), long(h), 2., false)
            .with_padding(Insets::all(around));
        host.layout();
        Self {
            host,
            around,
            card: None,
        }
    }
    pub fn on_card(mut self, room: f32, round: f32) -> Self {
        self.card = Some(Card {
            room: (room, room),
            round,
            color: None,
        });
        self
    }
    /// Makes the card this much taller than the widget needs, above and below.
    pub fn airy(mut self, room: f32) -> Self {
        if let Some(card) = &mut self.card {
            card.room.1 = room;
        }
        self
    }
    pub fn get(&mut self) -> &mut W {
        &mut self.host.widget
    }
    pub fn tick(&mut self, dt: f32) {
        self.host.layout();
        self.host.dispatch(&Event::Tick { dt_ms: dt * 1000. });
    }
    /// A place on the plane for a place of the widget, both from 0 to 1.
    pub fn place(&self, x: f32, y: f32) -> Point {
        let (w, h) = self.plane();
        let a = self.around;
        Point::new(a + (w - 2. * a) * x, a + (h - 2. * a) * y)
    }
    /// The middle of a part by its layout label, or of the whole.
    pub fn part(&mut self, label: &str, nth: usize) -> Point {
        fn find(n: &LayoutNode, label: &str, left: &mut usize) -> Option<Rect> {
            if n.label == label {
                if *left == 0 {
                    return Some(n.bounds);
                }
                *left -= 1;
            }
            n.children.iter().find_map(|n| find(n, label, left))
        }
        let mut left = nth;
        let node = self.host.layout();
        find(&node, label, &mut left).map_or_else(|| self.place(0.5, 0.5), |r| r.center())
    }
    /// Every part with its place, to find out what can be pressed.
    #[allow(dead_code)]
    pub fn parts(&mut self) -> Vec<(String, Rect)> {
        fn walk(n: &LayoutNode, out: &mut Vec<(String, Rect)>) {
            out.push((n.label.to_string(), n.bounds));
            n.children.iter().for_each(|n| walk(n, out));
        }
        let mut out = Vec::new();
        walk(&self.host.layout(), &mut out);
        out
    }
    pub fn point(&mut self, pos: Point) {
        self.host.dispatch(&Event::PointerMove(pos));
    }
    pub fn press(&mut self, pos: Point) {
        self.point(pos);
        self.host.dispatch(&Event::PointerDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
    }
    pub fn release(&mut self, pos: Point) {
        self.host.dispatch(&Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
    }
    pub fn click(&mut self, pos: Point) {
        self.press(pos);
        self.release(pos);
    }
    pub fn write(&mut self, text: &str) {
        self.host.dispatch(&Event::TextInput(text.into()));
    }
    fn board(&self) -> Option<(Rect, Card)> {
        let card = self.card?;
        let (w, h) = self.plane();
        let (x, y) = (self.around - card.room.0, self.around - card.room.1);
        let r = Rect::new(x, y, w - 2. * x, h - 2. * y);
        Some((r, card))
    }
}
/// An actor whatever its widget is.
pub trait Play: Subject {
    fn go_on(&mut self, dt: f32);
    fn wear(&mut self, theme: &Theme);
    /// The size of what is seen: the card, or the widget without one.
    fn body(&self) -> (f32, f32);
    /// This actor as something the stage can show.
    fn seen(&mut self) -> &mut dyn Subject;
}
impl<W: Widget> Play for Actor<W> {
    fn seen(&mut self) -> &mut dyn Subject {
        self
    }
    fn go_on(&mut self, dt: f32) {
        self.tick(dt);
    }
    fn wear(&mut self, theme: &Theme) {
        self.host.theme = theme.clone();
    }
    fn body(&self) -> (f32, f32) {
        let more = self.card.map_or((0., 0.), |c| c.room);
        let long = |v: u32, more: f32| v as f32 + 2. * (more - self.around);
        (
            long(self.host.width, more.0),
            long(self.host.height, more.1),
        )
    }
}
impl<W: Widget> Subject for Actor<W> {
    fn plane(&self) -> (f32, f32) {
        (self.host.width as f32, self.host.height as f32)
    }
    fn paint(&mut self, view: Rect, scale: f32) -> Picture {
        self.host.scale_factor = scale;
        self.host.layout();
        let long = |v: f32| (v * scale).ceil().max(1.) as u32;
        let mut map = Pixmap::with_physical_size(long(view.width), long(view.height), scale);
        // Any size at all, also far above what a screen needs.
        map.scale_factor = scale;
        let board = self.board();
        let ctx = self.host.context();
        let mut c = map.canvas_at(Point::new(view.x, view.y));
        if let Some((r, card)) = board {
            let t = ctx.theme;
            let round = CornerRadii::all(card.round);
            c.draw_elevation_shadow(r, round, 4, t.mode);
            c.fill_rounded_rect(r, round, card.color.unwrap_or(t.palette.surface));
            c.stroke_rounded_rect(r, round, 1., t.palette.border_subtle);
        }
        self.host.widget.paint(&mut c, &ctx);
        drop(c);
        Picture::new(&map, view)
    }
    fn edge(&self) -> Option<(Rect, f32)> {
        self.board().map(|(r, c)| (r, c.round))
    }
}
