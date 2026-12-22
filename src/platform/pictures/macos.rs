//! ImageIO, limited to one format and one frame.
use crate::image::{ImageData, ImageError, ImageError::*};
use crate::platform::macos::{NSPoint, NSRect, NSSize};
use std::ffi::{CStr, c_char, c_long, c_void};

type Ref = *mut c_void;
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: Ref);
    fn CFEqual(a: Ref, b: Ref) -> u8;
    fn CFDataCreate(alloc: Ref, bytes: *const u8, len: c_long) -> Ref;
    fn CFStringCreateWithCString(alloc: Ref, text: *const c_char, encoding: u32) -> Ref;
    fn CFDictionaryGetValue(dict: Ref, key: Ref) -> Ref;
    fn CFNumberGetValue(number: Ref, kind: isize, out: *mut c_void) -> u8;
}
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImagePropertyPixelWidth: Ref;
    static kCGImagePropertyPixelHeight: Ref;
    fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
    fn CGImageSourceGetType(source: Ref) -> Ref;
    fn CGImageSourceGetStatusAtIndex(source: Ref, index: usize) -> i32;
    fn CGImageSourceCopyPropertiesAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
    fn CGImageSourceCreateImageAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: Ref;
    fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
    fn CGImageGetWidth(image: Ref) -> usize;
    fn CGImageGetHeight(image: Ref) -> usize;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        row_bytes: usize,
        space: Ref,
        info: u32,
    ) -> Ref;
    fn CGContextDrawImage(ctx: Ref, rect: NSRect, image: Ref);
}
unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

const UTF8: u32 = 0x0800_0100;
const NUMBER_SINT64: isize = 4;
/// `kCGImageStatusComplete`.
const COMPLETE: i32 = 0;
/// `kCGImageAlphaPremultipliedLast`.
const RGBA_PREMULTIPLIED: u32 = 1;

/// A Core Foundation or Core Graphics object that this module releases.
struct Owned(Ref);
impl Owned {
    fn new(cf: Ref) -> Result<Self, ImageError> {
        if cf.is_null() {
            Err(Invalid)
        } else {
            Ok(Self(cf))
        }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: not null, and owned by a create or copy function's result.
        unsafe { CFRelease(self.0) };
    }
}
/// Releases what ImageIO autoreleased. Worker threads have no pool of their own.
struct Pool(*mut c_void);
impl Drop for Pool {
    fn drop(&mut self) {
        // SAFETY: pushed on this thread: a raw pointer keeps `Pool` from moving to another.
        unsafe { objc_autoreleasePoolPop(self.0) };
    }
}

pub(super) fn decode(
    bytes: &[u8],
    format: &CStr,
    max_pixels: usize,
) -> Result<ImageData, ImageError> {
    // SAFETY: popped by `Pool` on this thread, after everything below it was released.
    let _pool = Pool(unsafe { objc_autoreleasePoolPush() });
    let len = c_long::try_from(bytes.len()).map_err(|_| TooLarge)?;
    // SAFETY: the pointer and length are those of `bytes`, which CFData copies.
    let data = Owned::new(unsafe { CFDataCreate(std::ptr::null_mut(), bytes.as_ptr(), len) })?;
    // SAFETY: a CFData, and no options.
    let source = unsafe { CGImageSourceCreateWithData(data.0, std::ptr::null_mut()) };
    let source = Owned::new(source)?;
    // Another format that hides behind the signature does not get a decoder.
    // SAFETY: a NUL-terminated string and a live image source. The type is borrowed from it.
    unsafe {
        let name = CFStringCreateWithCString(std::ptr::null_mut(), format.as_ptr(), UTF8);
        let name = Owned::new(name)?;
        let found = CGImageSourceGetType(source.0);
        if found.is_null() || CFEqual(found, name.0) == 0 {
            return Err(Unsupported);
        }
    }
    // The header alone has the size. Nothing is decoded before this check.
    let (width, height) = size(source.0)?;
    let count = width as usize * height as usize;
    if width == 0 || height == 0 {
        return Err(Invalid);
    }
    let len = ImageData::byte_len(width, height).ok_or(TooLarge)?;
    if count > max_pixels {
        return Err(TooLarge);
    }
    // SAFETY: a live image source.
    if unsafe { CGImageSourceGetStatusAtIndex(source.0, 0) } != COMPLETE {
        return Err(Invalid);
    }
    // SAFETY: a live image source with an image at 0.
    let image = unsafe { CGImageSourceCreateImageAtIndex(source.0, 0, std::ptr::null_mut()) };
    let image = Owned::new(image)?;
    // SAFETY: a live image.
    let real = unsafe { (CGImageGetWidth(image.0), CGImageGetHeight(image.0)) };
    if real != (width as usize, height as usize) {
        return Err(Invalid);
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).map_err(|_| TooLarge)?;
    pixels.resize(len, 0u8);
    // SAFETY: the buffer has `height` rows of `width` RGBA pixels, and outlives the context, which
    // is released at the end of this block.
    unsafe {
        let space = Owned::new(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
        let context = Owned::new(CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width as usize,
            height as usize,
            8,
            width as usize * 4,
            space.0,
            RGBA_PREMULTIPLIED,
        ))?;
        let all = NSRect {
            origin: NSPoint { x: 0., y: 0. },
            size: NSSize {
                width: f64::from(width),
                height: f64::from(height),
            },
        };
        CGContextDrawImage(context.0, all, image.0);
    }
    for pixel in pixels.chunks_exact_mut(4) {
        let a = u32::from(pixel[3]);
        if a != 0 && a != 255 {
            for c in &mut pixel[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    ImageData::new(width, height, pixels).ok_or(Invalid)
}
/// The width and height that the header has.
fn size(source: Ref) -> Result<(u32, u32), ImageError> {
    // SAFETY: a live image source. The numbers are borrowed from `all`, which lives until the end.
    unsafe {
        let all = CGImageSourceCopyPropertiesAtIndex(source, 0, std::ptr::null_mut());
        let all = Owned::new(all)?;
        let read = |key: Ref| {
            let number = CFDictionaryGetValue(all.0, key);
            let mut value = 0i64;
            if number.is_null()
                || CFNumberGetValue(number, NUMBER_SINT64, (&raw mut value).cast()) == 0
            {
                return Err(Invalid);
            }
            u32::try_from(value).map_err(|_| Invalid)
        };
        Ok((
            read(kCGImagePropertyPixelWidth)?,
            read(kCGImagePropertyPixelHeight)?,
        ))
    }
}
