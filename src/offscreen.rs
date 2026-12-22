//! Offscreen rendering: paint a widget subtree (or any drawing closure) into a [`Pixmap`],
//! then blit it with opacity and a transform for drag previews, entrance fades and
//! rotated or scaled cards.
//!
//! ```no_run
//! use rusty_gui::prelude::*;
//! use rusty_gui::offscreen::render_widget;
//!
//! # fn demo(card: &Card, bounds: Rect, ctx: &UiContext<'_>, canvas: &mut Canvas<'_>) {
//! // `card` was laid out at `bounds` already.
//! let preview = render_widget(card, bounds, ctx, 2.0).unwrap_or_else(|| Pixmap::new(1, 1, 2.0));
//! canvas.draw_pixmap_rotated(&preview, bounds, bounds.center(), 0.05, 0.8);
//! # }
//! ```

use crate::color::Color;
use crate::geometry::{Rect, Size};
use crate::paint::render_layer;
use crate::paint::{Canvas, Pixmap};
use crate::widget::{UiContext, Widget};

/// Renders `draw` into a transparent pixmap covering `bounds` at `scale_factor`.
///
/// The closure paints in the same logical coordinates as the window, so a widget that was
/// laid out at `bounds` paints into the layer unchanged. `bounds` is snapped outward to
/// whole device pixels; use [`Pixmap::logical_size`] for the layer's logical size.
/// Returns `None` for empty, non-finite or oversized bounds.
#[must_use]
pub fn render_to_pixmap(
    bounds: Rect,
    scale_factor: f32,
    draw: impl FnOnce(&mut Canvas<'_>),
) -> Option<Pixmap> {
    render_layer(bounds, scale_factor, draw).map(|(pixmap, _)| pixmap)
}

/// Renders `widget`, already laid out at `bounds`, into a transparent pixmap.
///
/// Only the widget's own paint pass runs (no events, no layout), so the call is side-effect
/// free and safe to repeat. Overlays the widget registers elsewhere are not captured.
#[must_use]
pub fn render_widget(
    widget: &dyn Widget,
    bounds: Rect,
    ctx: &UiContext<'_>,
    scale_factor: f32,
) -> Option<Pixmap> {
    render_to_pixmap(bounds, scale_factor, |canvas| widget.paint(canvas, ctx))
}

/// Most pixels of a small copy.
const MAX_SMALL: f32 = 4_000_000.0;

/// Renders `draw` over `background` at less than one pixel for each logical one, to look at what a
/// drawing shows as a whole: its colors as they are mixed, whatever draws them.
///
/// `scale` is above 0 and at most 1. A pixel has the mean color of the part it stands for. In a
/// browser the host paints the copy with the fonts of the page. Returns `None` for an empty or
/// oversized copy, and where nobody can read what was painted.
#[must_use]
pub fn render_small(
    size: Size,
    scale: f32,
    background: Color,
    draw: impl FnOnce(&mut Canvas<'_>),
) -> Option<Pixmap> {
    let (width, height) = ((size.width * scale).ceil(), (size.height * scale).ceil());
    if !(scale > 0.0 && scale <= 1.0 && width >= 1.0 && height >= 1.0) || width * height > MAX_SMALL
    {
        return None;
    }
    let mut copy = Pixmap::small(width as u32, height as u32, scale);
    if (copy.width as f32, copy.height as f32) != (width, height) {
        return None;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut scene = crate::scene::SceneBuilder::with_background(background);
        draw(&mut Canvas::record(&mut scene, size.width, size.height));
        crate::platform::portable::small_copy(&scene.finish(), &mut copy)?;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if crate::platform::portable::has_host_fonts() {
            return None;
        }
        let mut canvas = copy.canvas();
        canvas.clear(background);
        draw(&mut canvas);
    }
    Some(copy)
}
