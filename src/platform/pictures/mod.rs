//! Pictures that only the system can decode: WebP and AVIF.
//!
//! [`crate::image::decode`] has its own bounded decoders and never calls the system. Outside
//! pictures such as those in mail are often WebP or AVIF, which this module hands to the decoder
//! that comes with the system:
//!
//! | Platform | Decoder |
//! |---|---|
//! | macOS | ImageIO |
//! | Windows | The Windows Imaging Component, AVIF with the extension of the Microsoft Store |
//! | Linux | WebP with an installed libwebp |
//! | Others | None |
//!
//! The decoder of Windows makes the colors of an AVIF slightly stronger than others do, because it does
//! not follow the matrix that the file names, and it leaves out transparency.
//!
//! Without a decoder [`decode`] answers [`ImageError::Unsupported`]: say so and offer to open the
//! file with another program.
//!
//! Only files with a WebP or AVIF signature reach the system, and it has to find the same format.
//! The size in the header is checked before a pixel is decoded or allocated. Decoding blocks:
//! call it from a worker thread.
#[cfg(windows)]
pub(crate) mod com;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
use crate::image::{ImageData, ImageError, MAX_IMAGE_BYTES};

/// Whether the file says that it is a WebP or AVIF picture. Says nothing about its content.
#[must_use]
pub fn is_system_picture(bytes: &[u8]) -> bool {
    format(bytes).is_some()
}
/// The name macOS has for the format of the file.
fn format(bytes: &[u8]) -> Option<&'static std::ffi::CStr> {
    match bytes.get(..12)? {
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => {
            Some(c"org.webmproject.webp")
        }
        [
            _,
            _,
            _,
            _,
            b'f',
            b't',
            b'y',
            b'p',
            b'a',
            b'v',
            b'i',
            b'f' | b's',
        ] => Some(c"public.avif"),
        _ => None,
    }
}
/// The width and height in the header of a WebP file. Other files have none.
fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let at = |i: usize| bytes.get(i).copied().map(u32::from);
    let two = |i: usize| Some(at(i)? | at(i + 1)? << 8);
    match (bytes.get(8..12)?, bytes.get(12..16)?) {
        (b"WEBP", b"VP8 ") => Some((two(26)? & 0x3fff, two(28)? & 0x3fff)),
        (b"WEBP", b"VP8L") => {
            let bits = two(21)? | two(23)? << 16;
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        (b"WEBP", b"VP8X") => {
            let side = |i: usize| Some((two(i)? | at(i + 2)? << 16) + 1);
            Some((side(24)?, side(27)?))
        }
        _ => None,
    }
}
/// The first picture of a moving WebP file as a file of its own, and where it stands.
#[cfg(target_os = "linux")]
struct Frame {
    file: Vec<u8>,
    x: usize,
    y: usize,
}
#[cfg(target_os = "linux")]
fn first_frame(bytes: &[u8]) -> Option<Frame> {
    let four = |at: usize| {
        let b = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let mut at = 12;
    loop {
        let (kind, size) = (bytes.get(at..at + 4)?, four(at + 4)?);
        let body = bytes.get(at + 8..(at + 8).checked_add(size)?)?;
        if kind != b"ANMF" {
            // Every part has an even length.
            at += 8 + size + size % 2;
            continue;
        }
        let place = |n: usize| {
            let b = body.get(n..n + 3)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], 0]) as usize * 2)
        };
        let picture = body.get(16..)?;
        let mut file = b"RIFF\0\0\0\0WEBP".to_vec();
        if picture.starts_with(b"ALPH") {
            // Transparency beside a picture needs the long header, with the size of the frame.
            file.extend(b"VP8X\x0a\0\0\0\x10\0\0\0");
            file.extend(body.get(6..12)?);
        }
        file.extend(picture);
        let length = u32::try_from(file.len() - 8).ok()?;
        file[4..8].copy_from_slice(&length.to_le_bytes());
        return Some(Frame {
            file,
            x: place(0)?,
            y: place(3)?,
        });
    }
}
/// Decodes any picture that can be shown here: with [`decode_image`](crate::decode_image) what the
/// crate reads by itself, and with [`decode`] what only the system can. `max_pixels` limits the
/// second kind, the first has limits of its own.
///
/// # Errors
/// What [`decode`] or [`decode_image`](crate::decode_image) reports.
pub fn decode_any(bytes: &[u8], max_pixels: usize) -> Result<ImageData, ImageError> {
    if is_system_picture(bytes) {
        decode(bytes, max_pixels)
    } else {
        crate::image::decode(bytes)
    }
}
/// Decodes a WebP or AVIF picture, or the first frame of a moving one, in sRGB.
///
/// # Errors
/// [`ImageError::TooLarge`] when the picture has more than `max_pixels` pixels or the file or
/// the result is over [`MAX_IMAGE_BYTES`], [`ImageError::Unsupported`] for other formats and on
/// a system without a decoder, and [`ImageError::Invalid`] for a broken or incomplete file.
pub fn decode(bytes: &[u8], max_pixels: usize) -> Result<ImageData, ImageError> {
    let format = format(bytes).ok_or(ImageError::Unsupported)?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooLarge);
    }
    // Too large a claim does not even reach the system.
    if let Some((width, height)) = webp_size(bytes) {
        let len = ImageData::byte_len(width, height).ok_or(ImageError::TooLarge)?;
        if len / 4 > max_pixels {
            return Err(ImageError::TooLarge);
        }
    }
    #[cfg(target_os = "macos")]
    return macos::decode(bytes, format, max_pixels);
    #[cfg(not(target_os = "macos"))]
    let _ = format;
    #[cfg(windows)]
    return windows::decode(bytes, max_pixels);
    #[cfg(target_os = "linux")]
    return linux::decode(bytes, max_pixels);
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        let _ = max_pixels;
        Err(ImageError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::webp_size;

    #[test]
    fn the_size_of_every_kind_of_webp_is_read_from_its_header() {
        let file = |name: &str| {
            std::fs::read(format!(
                "{}/tests/fixtures/{name}",
                env!("CARGO_MANIFEST_DIR")
            ))
            .expect("fixture")
        };
        for (name, size) in [
            ("corners-24x16.webp", (24, 16)),
            ("corners-lossy-24x16.webp", (24, 16)),
            ("two-frames-24x16.webp", (24, 16)),
            ("huge-16000x5000.webp", (16000, 5000)),
        ] {
            let bytes = file(name);
            assert_eq!(webp_size(&bytes), Some(size), "{name}");
            for end in 0..bytes.len() {
                let _ = webp_size(&bytes[..end]);
                #[cfg(target_os = "linux")]
                let _ = super::first_frame(&bytes[..end]);
            }
        }
        assert_eq!(webp_size(&file("corners-24x16.avif")), None);
    }
}
