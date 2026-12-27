//! Letters of a browser's fonts, for text that this library puts into pixels itself: words on
//! something that turns, and documents.

use super::{FontWeight, RasterPlacement, line_height, text_style};
use crate::platform::portable;
use crate::ttf::RasterGlyph;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    /// Paints one letter on its line and writes how much of each pixel it covers. Returns how
    /// wide it is. Without a place to write to it only measures.
    fn rg_letter(
        letter: u32,
        face: i32,
        em: f32,
        left: u32,
        above: u32,
        width: u32,
        height: u32,
        out: *mut u8,
    ) -> f32;
}

/// How wide a letter is, `em` pixels large.
pub(crate) fn letter_width(c: char, face: i32, em: f32) -> f32 {
    // SAFETY: a synchronous import that never calls back. Without a place it writes nothing.
    unsafe { rg_letter(c.into(), face, em, 0, 0, 0, 0, std::ptr::null_mut()) }
}

/// How much of each of `size` pixels a letter covers that starts at `at` on its line.
pub(crate) fn letter_mask(
    c: char,
    face: i32,
    em: f32,
    at: (u32, u32),
    size: (u32, u32),
) -> Vec<u8> {
    let mut data = vec![0u8; size.0 as usize * size.1 as usize];
    // SAFETY: a synchronous import that never calls back. It writes `width * height` bytes at
    // `data`, which is how long that is.
    unsafe {
        rg_letter(
            c.into(),
            face,
            em,
            at.0,
            at.1,
            size.0,
            size.1,
            data.as_mut_ptr(),
        );
    }
    data
}

/// The letters by their face and their size in tenths of a pixel, and the bytes of all of them.
type Letters = (usize, HashMap<(char, i32, u32), Arc<RasterGlyph>>);

/// The most bytes of letters that are kept.
const KEPT: usize = 4 << 20;
/// Larger letters than this are not made, in pixels to the em.
const LARGEST: f32 = 1024.;

fn letter(c: char, face: i32, tenths: u32) -> Arc<RasterGlyph> {
    thread_local!(static LETTERS: RefCell<Letters> = RefCell::default());
    let key = (c, face, tenths);
    if let Some(known) = LETTERS.with_borrow(|(_, all)| all.get(&key).cloned()) {
        return known;
    }
    let em = tenths as f32 / 10.;
    let advance = letter_width(c, face, em);
    let advance = if advance.is_finite() {
        advance.clamp(0., em * 4.)
    } else {
        0.
    };
    let empty = c.is_whitespace() || c.is_control();
    // Room around the letter for what hangs over.
    let left = (em * 0.35).ceil() as u32;
    let above = (em * 1.15).ceil() as u32;
    let (width, height) = if empty {
        (0, 0)
    } else {
        (advance.ceil() as u32 + left * 2, (em * 1.6).ceil() as u32)
    };
    let made = Arc::new(RasterGlyph {
        width,
        height,
        offset_x: -(left as i32),
        offset_y: -(above as i32),
        advance,
        coverage: if empty {
            Vec::new()
        } else {
            letter_mask(c, face, em, (left, above), (width, height))
        },
    });
    LETTERS.with_borrow_mut(|(bytes, all)| {
        if *bytes > KEPT {
            all.clear();
            *bytes = 0;
        }
        *bytes += made.coverage.len() + size_of::<RasterGlyph>();
        all.insert(key, made.clone());
    });
    made
}

/// The letters of a line one after the other, as wide together as the browser measures them.
pub(crate) fn line(
    text: &str,
    font_size: f32,
    scale: f32,
    weight: FontWeight,
) -> Option<Vec<RasterPlacement>> {
    let whole = portable::width(text, font_size, weight)? * scale;
    let px = font_size * scale;
    if px > LARGEST {
        return None;
    }
    let (role, slant, _, _) = text_style();
    let face = portable::face(weight, role, slant);
    let letters: Vec<_> = text
        .chars()
        .map(|c| letter(c, face, (px * 10.).round().max(10.) as u32))
        .collect();
    let sum: f32 = letters.iter().map(|l| l.advance).sum();
    let fit = if sum > 0. { whole / sum } else { 1. };
    // The page centers the em on the line, and the middle of the em lies this far above the letters'
    // own line.
    let baseline = line_height(font_size) * scale * 0.5 + px * 0.34;
    let mut pen = 0.;
    Some(
        letters
            .into_iter()
            .map(|raster| {
                let x_px = pen;
                pen += raster.advance * fit;
                RasterPlacement {
                    x_px,
                    baseline_y_px: baseline,
                    raster,
                }
            })
            .collect(),
    )
}
