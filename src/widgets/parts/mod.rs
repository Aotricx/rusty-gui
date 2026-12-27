//! The parts whole apps are made of: a map, a pane to pull up, shelves, cards with pictures,
//! times to book, a basket, a card to pay with, words that follow a song, a house and a ticket.
use super::{
    draw_icon,
    glance::{
        home_parts::{Act, Controls, Deed, Look, Sign, draw_sign, ink_on, paper, text},
        line,
    },
    line_label,
};
use crate::{
    AccessAction, AccessValue, IconName, font, input::RouteItem, prelude::*, text::TextLayout,
};

mod basket;
mod house_model;
mod map_view;
mod payment_field;
mod picture_card;
mod pull_up_sheet;
mod shelf;
mod slot_picker;
mod synced_lyrics;
mod tear_ticket;
mod variant_picker;
pub use basket::*;
pub use house_model::*;
pub use map_view::*;
pub use payment_field::*;
pub use picture_card::*;
pub use pull_up_sheet::*;
pub use shelf::*;
pub use slot_picker::*;
pub use synced_lyrics::*;
pub use tear_ticket::*;
pub use variant_picker::*;

/// How a button of a part looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    /// The one action that matters.
    Main,
    /// Everything else.
    Quiet,
    /// Words that can be pressed.
    Plain,
}
/// A button with words in the middle.
fn button(
    c: &mut Canvas<'_>,
    r: Rect,
    words: &str,
    (tone, look, usable): (Tone, Look, bool),
    t: &Theme,
) {
    let (p, round) = (
        &t.palette,
        CornerRadii::all(t.radii.control().min(r.height * 0.5)),
    );
    let (fill, ink) = match (tone, usable) {
        (_, false) => (Some(p.surface_sunken), p.muted),
        (Tone::Main, _) => {
            let k = match look {
                Look { press: true, .. } => 0.2,
                Look { hover: true, .. } => 0.1,
                _ => 0.,
            };
            (Some(p.accent.mix(p.surface, k)), p.accent_text)
        }
        (Tone::Quiet, _) => (Some(plate(look, p.surface_control, t)), p.text),
        (Tone::Plain, _) => (
            (look.hover || look.press).then(|| plate(look, p.surface, t)),
            p.accent_ink,
        ),
    };
    if let Some(fill) = fill {
        c.fill_rounded_rect(r, round, fill);
    }
    if tone == Tone::Quiet && usable {
        c.stroke_rounded_rect(r, round, t.border_width(), p.control_border(look.hover));
    }
    ring(c, r, round, look, t);
    let inner = r.inset(Insets::symmetric(t.spacing.s2, 0.));
    let weight = if tone == Tone::Main {
        FontWeight::SemiBold
    } else {
        FontWeight::Medium
    };
    line_label(c, inner, words, t.type_scale.copy, weight, ink, true);
}
/// The fill of something that can be pressed.
fn plate(look: Look, rest: Color, t: &Theme) -> Color {
    match look {
        Look { press: true, .. } => t.palette.press,
        Look { hover: true, .. } => t.palette.hover,
        _ => rest,
    }
}
/// The ring of the keyboard.
fn ring(c: &mut Canvas<'_>, r: Rect, round: CornerRadii, look: Look, t: &Theme) {
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, t.palette.focus);
    }
}
/// A round button that floats above a picture or a map.
fn disc(
    c: &mut Canvas<'_>,
    r: Rect,
    look: Look,
    t: &Theme,
    sign: impl FnOnce(&mut Canvas<'_>, Rect, Color),
) {
    let (p, round) = (&t.palette, CornerRadii::all(r.height * 0.5));
    c.draw_elevation_shadow(r, round, 1, t.mode);
    c.fill_rounded_rect(r, round, plate(look, p.surface_overlay, t));
    c.stroke_rounded_rect(r, round, t.border_width(), p.border_subtle);
    ring(c, r, round, look, t);
    let side = t.spacing.s4;
    let o = r.center();
    let at = Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side);
    sign(c, at, p.text);
}
/// `side` in the middle of `r`.
fn middle(r: Rect, side: f32) -> Rect {
    let o = r.center();
    Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side)
}
/// `r` grown around its middle until a finger can hit it.
fn reach(r: Rect, least: f32) -> Rect {
    let (w, h) = (r.width.max(least), r.height.max(least));
    let o = r.center();
    Rect::new(o.x - w * 0.5, o.y - h * 0.5, w, h)
}
/// Text in lines of `wide`.
fn wrap(words: &str, (size, weight): (f32, FontWeight), wide: f32) -> TextLayout {
    let words = crate::untrusted::display_text(words);
    TextLayout::wrapped(&words, size, weight, wide.max(1.)).aligned()
}
/// How high at most `most` lines of it are.
fn lines_height(words: &TextLayout, most: usize) -> f32 {
    words.lines.len().min(most) as f32 * font::line_height(words.font_size)
}
/// Draws at most `most` lines from the top of `r`, the last one with an ellipsis when more follow.
fn draw_lines(c: &mut Canvas<'_>, words: &TextLayout, r: Rect, most: usize, ink: Color) {
    let high = font::line_height(words.font_size);
    for i in 0..words.lines.len().min(most) {
        let row = Rect::new(r.x, r.y + i as f32 * high, r.width, high);
        if i + 1 == most && words.lines.len() > most {
            super::cut_line(c, row, words, i, ink);
        } else {
            c.draw_text_line(words, i, row_origin(row), ink);
        }
    }
}
fn row_origin(r: Rect) -> Point {
    Point::new(r.x, r.y)
}
/// What a part answers to a screen reader, when its controls know the target.
macro_rules! part_access {
    () => {
        fn handle_accessibility_action(
            &mut self,
            id: WidgetId,
            action: &AccessAction,
            ctx: &UiContext<'_>,
        ) -> EventResponse {
            let Some(act) = self.controls.access(id, action) else {
                return EventResponse::IGNORED;
            };
            if let Some(act) = act {
                self.act(act, ctx);
            }
            EventResponse {
                request_focus: true,
                request_tick: self.wants_tick(),
                ..EventResponse::HANDLED_REPAINT
            }
        }
    };
}
use part_access;
