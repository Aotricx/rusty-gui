//! Glance cards in a scene: the card while it grows, and the finger that touches it.
use super::{actor::Actor, motion::mix, picture::Picture, stage::Subject};
use rusty_gui::{Pixmap, prelude::*};

/// Free room around a card, for its shadow.
pub const AROUND: f32 = 48.;
pub const SNOW: Color = Color::rgb(243, 248, 250);
pub const INK: Color = Color::rgb(22, 28, 34);
/// An actor with any card in it.
pub type Any = Actor<Box<dyn Widget>>;

/// A card while it grows: what it has below its edge already is not seen yet.
pub struct Tile<'a> {
    pub actor: &'a mut Any,
    pub frame: (f32, f32),
}
impl Subject for Tile<'_> {
    fn plane(&self) -> (f32, f32) {
        self.actor.plane()
    }
    fn paint(&mut self, view: Rect, scale: f32) -> Picture {
        let plane = self.actor.plane();
        let full = (plane.0 - 2. * AROUND, plane.1 - 2. * AROUND);
        if full.0 - self.frame.0 < 0.5 && full.1 - self.frame.1 < 0.5 {
            return self.actor.paint(view, scale);
        }
        let host = &mut self.actor.host;
        host.scale_factor = scale;
        host.layout();
        let long = |v: f32| (v * scale).ceil().max(1.) as u32;
        let mut map = Pixmap::with_physical_size(long(view.width), long(view.height), scale);
        map.scale_factor = scale;
        let ctx = host.context();
        let mut c = map.canvas_at(Point::new(view.x, view.y));
        let card = Rect::new(AROUND, AROUND, self.frame.0, self.frame.1);
        let theme = ctx.theme;
        let round = CornerRadii::all(theme.radii.xxl);
        if theme.mode == ThemeMode::Light {
            c.draw_elevation_shadow(card, round, 1, theme.mode);
        }
        c.fill_rounded_rect(card, round, theme.palette.surface);
        let edge = theme.palette.border_subtle;
        c.stroke_rounded_rect(card, round, theme.border_width(), edge);
        // Rows on their way can start beside the card. The edges that move keep the room that a
        // corner of what is in it needs.
        let inner = Rect::new(card.x, card.y, card.width - 8., card.height - 8.);
        c.push_clip(inner);
        host.widget.paint(&mut c, &ctx);
        c.pop_clip();
        drop(c);
        Picture::new(&map, view)
    }
}

/// The tip of a finger: a disc that the picture shows through.
pub struct Tip {
    pub down: f32,
    pub light: bool,
}
impl Subject for Tip {
    fn plane(&self) -> (f32, f32) {
        (100., 100.)
    }
    fn paint(&mut self, view: Rect, scale: f32) -> Picture {
        let long = |v: f32| (v * scale).ceil().max(1.) as u32;
        let mut map = Pixmap::with_physical_size(long(view.width), long(view.height), scale);
        map.scale_factor = scale;
        let mut c = map.canvas_at(Point::new(view.x, view.y));
        let o = Point::new(50., 50.);
        let r = mix(40., 32., self.down);
        let (fill, rim) = if self.light { (INK, SNOW) } else { (SNOW, INK) };
        c.fill_circle(o, r + 2., rim.with_alpha(0.35));
        c.fill_circle(o, r, fill.with_alpha(mix(0.5, 0.8, self.down)));
        drop(c);
        Picture::new(&map, view)
    }
}
