//! libwebp, which most desktops install with their picture viewer or browser.
use super::first_frame;
use crate::image::{
    ImageData,
    ImageError::{self, Invalid, TooLarge, Unsupported},
};
use crate::platform::synth::dl::dynamic_api;
use std::ffi::c_int;
use std::sync::OnceLock;

dynamic_api! {
    struct WebP in [c"libwebp.so.7", c"libwebp.so.6", c"libwebp.so"] {
        WebPGetInfo: fn(*const u8, usize, *mut c_int, *mut c_int) -> c_int;
        WebPDecodeRGBAInto: fn(*const u8, usize, *mut u8, usize, c_int) -> *mut u8;
    }
}

fn library() -> Option<&'static WebP> {
    static LIBRARY: OnceLock<Option<WebP>> = OnceLock::new();
    LIBRARY.get_or_init(|| WebP::load().ok()).as_ref()
}

fn picture(lib: &WebP, bytes: &[u8], max_pixels: usize) -> Result<ImageData, ImageError> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: the library reads no more than the length it is told, and both numbers are ours.
    let known =
        unsafe { (lib.WebPGetInfo)(bytes.as_ptr(), bytes.len(), &raw mut width, &raw mut height) };
    let side = |v: c_int| u32::try_from(v).ok().filter(|v| *v > 0).ok_or(Invalid);
    if known == 0 {
        return Err(Invalid);
    }
    let (width, height) = (side(width)?, side(height)?);
    let len = ImageData::byte_len(width, height).ok_or(TooLarge)?;
    if len / 4 > max_pixels {
        return Err(TooLarge);
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).map_err(|_| TooLarge)?;
    pixels.resize(len, 0u8);
    let row = c_int::try_from(width * 4).map_err(|_| TooLarge)?;
    // SAFETY: the buffer has `height` rows of `row` bytes. The library writes nothing and answers
    // null when the picture does not fit into the length it is told.
    let drawn = unsafe {
        (lib.WebPDecodeRGBAInto)(bytes.as_ptr(), bytes.len(), pixels.as_mut_ptr(), len, row)
    };
    if drawn.is_null() {
        return Err(Invalid);
    }
    ImageData::new(width, height, pixels).ok_or(Invalid)
}

pub(super) fn decode(bytes: &[u8], max_pixels: usize) -> Result<ImageData, ImageError> {
    if !bytes.starts_with(b"RIFF") {
        return Err(Unsupported);
    }
    let lib = library().ok_or(Unsupported)?;
    let Some(frame) = first_frame(bytes) else {
        return picture(lib, bytes, max_pixels);
    };
    let (width, height) = super::webp_size(bytes).ok_or(Invalid)?;
    let part = picture(lib, &frame.file, max_pixels)?;
    let (w, h) = (part.width() as usize, part.height() as usize);
    let all = (width as usize, height as usize);
    if (w, h) == all {
        return Ok(part);
    }
    if frame.x + w > all.0 || frame.y + h > all.1 {
        return Err(Invalid);
    }
    let len = ImageData::byte_len(width, height).ok_or(TooLarge)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).map_err(|_| TooLarge)?;
    pixels.resize(len, 0u8);
    for (y, row) in part.rgba().chunks_exact(w * 4).enumerate() {
        let at = ((frame.y + y) * all.0 + frame.x) * 4;
        pixels[at..at + row.len()].copy_from_slice(row);
    }
    ImageData::new(width, height, pixels).ok_or(Invalid)
}
