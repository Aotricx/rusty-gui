//! Fields for values that a plain text box asks for badly: tags, one-time codes, stars, ranges,
//! spans of days, and commands chosen by direction.

mod code_input;
mod command_dial;
mod date_range;
mod number_field;
mod path_slider;
mod pull_lever;
mod range_slider;
mod star_rating;
mod tag_input;
mod way;

pub use code_input::CodeInput;
pub use command_dial::{CommandDial, DialItem};
pub use date_range::{DateRange, DateRangePicker};
pub use number_field::NumberField;
pub use path_slider::PathSlider;
pub(crate) use path_slider::draw_way;
pub use pull_lever::PullLever;
pub(crate) use pull_lever::{END as LEVER_END, KEY_MS as LEVER_MS, LeverLook, LeverPlace};
pub use range_slider::RangeSlider;
pub use star_rating::StarRating;
pub use tag_input::{IdentityToken, TagInput, recipient_tokens};
pub(crate) use way::{Trace, Way};

use crate::{Canvas, CornerRadii, Rect, Theme, UiContext, WidgetId};

/// The frame of a text field, drawn by fields that hold more than text.
struct FieldFrame {
    id: WidgetId,
    hovered: bool,
    disabled: bool,
    error: bool,
}
impl FieldFrame {
    fn paint(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.control());
        let focused = ctx.is_focused(self.id) && !self.disabled;
        let (ink, wide) = if self.disabled {
            (p.border_subtle, t.border_width())
        } else if self.error {
            (p.danger, t.input_border_width())
        } else if focused {
            (p.focus, t.input_border_width())
        } else {
            (p.field_border(self.hovered), t.border_width())
        };
        if focused && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
        }
        let fill = if self.disabled {
            p.bg
        } else {
            p.surface_sunken
        };
        c.fill_rounded_rect(r, radii, fill);
        c.stroke_rounded_rect(r, radii, wide, ink);
    }
}
/// Danger as text, readable on the surface of every theme.
pub(super) fn danger_text(t: &Theme) -> crate::Color {
    let p = &t.palette;
    if p.danger.contrast_ratio(p.surface) >= 4.5 {
        p.danger
    } else {
        p.text
    }
}

/// A function of the owner. It may bring what it needs, such as the currency of the person.
struct Own<F: ?Sized>(Box<F>);
impl<F: ?Sized> std::fmt::Debug for Own<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fn")
    }
}
