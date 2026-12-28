//! Interactive instruments, forecasts and live displays.
use super::home_parts::{Act, Controls, Deed, along, card_access, text};
use super::live_parts::{Field, Tones};
use super::{GlanceCard, GlanceSize, GlanceState, spoken};
use crate::{AccessAction, prelude::*, widgets::draw_icon};
use std::{cell::Cell, f32::consts::TAU};

mod notes;
pub use notes::*;
mod forecast;
pub use forecast::*;
mod frame;
use frame::*;
mod instruments;
pub use instruments::*;
mod outside;
pub use outside::*;
mod indoors;
pub use indoors::*;

// The illustrations share a 144 by 100 drafting grid, with space at the sides
// for a wider landscape. Keep circular instruments circular on narrow phones.
fn field<'a, 'b>(c: &'a mut Canvas<'b>, r: Rect) -> Field<'a, 'b> {
    let scale = (r.width / 144.).min(r.height / 100.);
    Field {
        c,
        scale,
        o: Point::new(r.center().x, r.center().y - scale * 50.),
    }
}
fn tone(ink: Tones<'_>, index: usize, l: f32) -> Color {
    ink.of(index, [l; 2], 0.15)
}
