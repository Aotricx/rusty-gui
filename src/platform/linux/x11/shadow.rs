//! The shadow of a window that draws its own title bar. A window manager leaves windows without
//! its frame without a shadow too, so on Plasma the window hands one over
//! (`_KDE_NET_WM_SHADOW`). Mutter draws one by itself.

use super::{Conn, Handle, Window, Xid};
use crate::platform::x11_scale;
use std::ffi::c_ulong;
use std::ptr::null_mut;
use std::rc::Rc;

/// How far the shadow reaches above, beside and below the window, in points.
const REACH: [f32; 3] = [22., 34., 50.];
/// How dark it is right at the window.
const STRENGTH: f32 = 0.5;

/// The pictures of the shadow on the server, freed with the window.
pub(super) struct Shadow {
    c: Rc<Conn>,
    tiles: Vec<Xid>,
}

impl Drop for Shadow {
    fn drop(&mut self) {
        for tile in &self.tiles {
            // SAFETY: made in `tile` on this connection and freed once.
            unsafe { (self.c.x.XFreePixmap)(self.c.display, *tile) };
        }
    }
}

/// How dark the shadow is `across` and `down` from the window, each as a part of its reach.
fn darkness(across: f32, down: f32) -> u8 {
    let left = (1. - across.hypot(down)).max(0.);
    (left * left * left * STRENGTH * 255.).round() as u8
}

/// One tile as rows of BGRA pixels. `side` and `end` say where the window is: -1 to the left of
/// the tile or above it, 1 to the right or below, 0 beside its whole length.
fn pixels((width, height): (u32, u32), side: i8, end: i8) -> Vec<u8> {
    let part = |at: u32, length: u32, window: i8| {
        let at = (at as f32 + 0.5) / length as f32;
        match window {
            0 => 0.,
            1 => 1. - at,
            _ => at,
        }
    };
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            [
                0,
                0,
                0,
                darkness(part(x, width, side), part(y, height, end)),
            ]
        })
        .collect()
}

impl Window {
    /// Gives the window its shadow where the window manager takes one.
    pub(super) fn cast_shadow(&self) -> Option<Shadow> {
        // An atom nobody has asked for belongs to nobody.
        // SAFETY: plain calls on a live connection.
        let property =
            unsafe { (self.c.x.XInternAtom)(self.c.display, c"_KDE_NET_WM_SHADOW".as_ptr(), 1) };
        if property == 0 {
            return None;
        }
        let [top, side, bottom] = REACH.map(|points| x11_scale::pixels(points).max(1) as u32);
        let mut shadow = Shadow {
            c: Rc::clone(&self.c),
            tiles: Vec::with_capacity(8),
        };
        // From the top around the window with the clock.
        for (size, beside, above) in [
            ((1, top), 0, 1),
            ((side, top), -1, 1),
            ((side, 1), -1, 0),
            ((side, bottom), -1, -1),
            ((1, bottom), 0, -1),
            ((side, bottom), 1, -1),
            ((side, 1), 1, 0),
            ((side, top), 1, 1),
        ] {
            let tile = self.tile(size, &mut pixels(size, beside, above))?;
            shadow.tiles.push(tile);
        }
        let mut values: Vec<c_ulong> = shadow.tiles.clone();
        values.extend([top, side, bottom, side].map(c_ulong::from));
        const CARDINAL: Xid = 6;
        self.set_property(property, CARDINAL, &values);
        Some(shadow)
    }

    /// A picture with transparency on the server.
    fn tile(&self, (width, height): (u32, u32), bgra: &mut [u8]) -> Option<Xid> {
        let (x, display) = (&self.c.x, self.c.display);
        // SAFETY: `bgra` holds `width * height` pixels of four bytes, and the image lets go of
        // them before it is destroyed.
        unsafe {
            let tile = (x.XCreatePixmap)(display, self.c.root, width, height, 32);
            let gc: Handle = (x.XCreateGC)(display, tile, 0, null_mut());
            let image = (x.XCreateImage)(
                display,
                null_mut(),
                32,
                2,
                0,
                null_mut(),
                width,
                height,
                32,
                0,
            );
            if !image.is_null() && !gc.is_null() {
                (*image).order = 0;
                (*image).data = bgra.as_mut_ptr().cast();
                (x.XPutImage)(display, tile, gc, image, 0, 0, 0, 0, width, height);
                (*image).data = null_mut();
            }
            if !gc.is_null() {
                (x.XFreeGC)(display, gc);
            }
            if image.is_null() {
                (x.XFreePixmap)(display, tile);
                return None;
            }
            (x.XDestroyImage)(image);
            Some(tile)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadow_is_darkest_at_the_window_and_has_no_seams() {
        let dark = |tile: &[u8], at: usize| tile[at * 4 + 3];
        let (right, corner) = (pixels((34, 1), -1, 0), pixels((34, 34), -1, -1));
        assert!((0..33).all(|x| dark(&right, x) >= dark(&right, x + 1)));
        assert!(dark(&right, 0) > 100 && dark(&right, 33) == 0);
        let next = (0..34).map(|x| dark(&right, x).abs_diff(dark(&corner, x)));
        assert!(
            next.max() < Some(4),
            "the corner goes on where the side ends"
        );
    }
}
