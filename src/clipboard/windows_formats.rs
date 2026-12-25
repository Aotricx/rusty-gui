//! What Windows programs put on the clipboard and into a drag, as bytes: bitmaps without a file
//! header, HTML with counted places, and lists of files. No calls to the system, so it is tested
//! everywhere.

use crate::image::{ImageData, decode_bmp};
use std::path::{Path, PathBuf};

/// The size of the oldest bitmap header, which every other one begins with.
const INFO_HEADER: usize = 40;

/// The picture of a `CF_DIB`: a bitmap file without its first 14 bytes.
pub(crate) fn image_of_dib(dib: &[u8]) -> Option<ImageData> {
    let word = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = word(0)? as usize;
    let (bits, packing) = (word(12)? >> 16, word(16)?);
    // The masks of the three colours stand behind the oldest header and inside newer ones.
    let masks = match (header, packing) {
        (INFO_HEADER, 3) => 12,
        (INFO_HEADER, 6) => 16,
        _ => 0,
    };
    // A table of colours, which 24 and 32 bits only have as a hint.
    let colours = word(32)? as usize;
    let offset = 14
        + header
            .checked_add(masks)?
            .checked_add(colours.checked_mul(4)?)?;
    let mut file = Vec::with_capacity(14 + dib.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&u32::try_from(14 + dib.len()).ok()?.to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&u32::try_from(offset).ok()?.to_le_bytes());
    file.extend_from_slice(dib);
    // Some programs count the picture wrongly here. Zero asks for the size it must have.
    file.get_mut(34..38)?.fill(0);
    let image = decode_bmp(&file).ok()?;
    // Screenshots leave the fourth byte empty, which would make them invisible.
    if bits == 32 && image.rgba().chunks_exact(4).all(|p| p[3] == 0) {
        let mut pixels = image.rgba().to_vec();
        pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        return ImageData::new(image.width(), image.height(), pixels);
    }
    Some(image)
}

/// A `CF_DIB` of `image` on white, because programs that ask for it know nothing of transparency.
pub(crate) fn dib_of_image(image: &ImageData) -> Vec<u8> {
    let (width, height, pixels) = (image.width(), image.height(), image.rgba());
    let mut dib = Vec::with_capacity(INFO_HEADER + pixels.len());
    let planes_and_bits = 1 | 32 << 16;
    for word in [INFO_HEADER as u32, width, height, planes_and_bits, 0] {
        dib.extend_from_slice(&word.to_le_bytes());
    }
    dib.extend_from_slice(&(pixels.len() as u32).to_le_bytes());
    dib.extend_from_slice(&[0; 16]);
    for row in pixels.chunks_exact(width.max(1) as usize * 4).rev() {
        for p in row.chunks_exact(4) {
            let on_white = |c: u8| {
                let (c, a) = (u32::from(c), u32::from(p[3]));
                ((c * a + 255 * (255 - a) + 127) / 255) as u8
            };
            dib.extend_from_slice(&[on_white(p[2]), on_white(p[1]), on_white(p[0]), 0]);
        }
    }
    dib
}

/// `html` as "HTML Format": UTF-8 behind a header that counts its bytes.
pub(crate) fn html_format(html: &str) -> Vec<u8> {
    const BEFORE: &str = "<html><body>\r\n<!--StartFragment-->";
    const AFTER: &str = "<!--EndFragment-->\r\n</body></html>";
    let header = |start: usize, from: usize, to: usize, end: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\nStartFragment:{from:010}\r\nEndFragment:{to:010}\r\n"
        )
    };
    let start = header(0, 0, 0, 0).len();
    let from = start + BEFORE.len();
    let to = from + html.len();
    let mut out = header(start, from, to, to + AFTER.len());
    out.extend([BEFORE, html, AFTER]);
    out.push('\0');
    out.into_bytes()
}

/// The part of "HTML Format" that was copied.
pub(crate) fn html_fragment(bytes: &[u8]) -> Option<String> {
    let place = |name: &[u8]| -> Option<usize> {
        let head = &bytes[..bytes.len().min(1024)];
        let at = head.windows(name.len()).position(|w| w == name)? + name.len();
        let digits = head[at..].iter().take_while(|b| b.is_ascii_digit()).count();
        std::str::from_utf8(&head[at..at + digits])
            .ok()?
            .parse()
            .ok()
    };
    let (from, to) = (place(b"StartFragment:")?, place(b"EndFragment:")?);
    let html = String::from_utf8_lossy(bytes.get(from..to)?).into_owned();
    (!html.is_empty()).then_some(html)
}

/// `DROPFILES` with full paths behind it.
pub(crate) fn file_list(files: &[PathBuf], wide: impl Fn(&Path) -> Vec<u16>) -> Vec<u8> {
    // Where the paths start, two numbers for a place, not in a frame, UTF-16.
    let mut out: Vec<u8> = [20_u32, 0, 0, 0, 1]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    for file in files {
        out.extend(wide(file).into_iter().chain([0]).flat_map(u16::to_le_bytes));
    }
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> ImageData {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 255, // red, green
            0, 0, 255, 255, 10, 20, 30, 255, // blue, dark
        ];
        ImageData::new(2, 2, pixels).unwrap()
    }

    /// A pasted screenshot was empty: it says nothing of transparency, with zeros.
    #[test]
    fn a_screenshot_is_read_as_it_looked() {
        let dib = dib_of_image(&picture());
        assert_eq!(image_of_dib(&dib).unwrap().rgba(), picture().rgba());

        // The same as the system makes it of a bitmap: masks behind the header, and a size that
        // counts the padding of the memory too.
        let mut masked = dib[..40].to_vec();
        masked[16] = 3;
        masked[20..24].copy_from_slice(&999_u32.to_le_bytes());
        for mask in [0xff_0000_u32, 0xff00, 0xff] {
            masked.extend(mask.to_le_bytes());
        }
        masked.extend(&dib[40..]);
        masked.extend([0; 7]);
        assert_eq!(image_of_dib(&masked).unwrap().rgba(), picture().rgba());
        assert!(image_of_dib(&dib[..30]).is_none());
    }

    #[test]
    fn a_see_through_picture_stands_on_white_in_programs_that_know_no_better() {
        let clear = ImageData::new(1, 1, vec![0; 4]).unwrap();
        assert_eq!(dib_of_image(&clear)[40..], [255, 255, 255, 0]);
    }

    #[test]
    fn copied_html_counts_its_bytes() {
        let made = html_format("<b>Größe</b>");
        assert_eq!(html_fragment(&made).unwrap(), "<b>Größe</b>");
        assert!(html_fragment(b"Version:0.9\r\nStartFragment:5\r\nEndFragment:99999").is_none());
        assert!(html_fragment(b"").is_none());
    }

    #[test]
    fn a_list_of_files_ends_with_an_empty_path() {
        let made = file_list(&[PathBuf::from("a"), PathBuf::from("ü")], |p| {
            p.to_string_lossy().encode_utf16().collect()
        });
        assert_eq!(made[..4], 20_u32.to_le_bytes());
        assert_eq!(made[20..], [b'a', 0, 0, 0, 0xfc, 0, 0, 0, 0, 0]);
    }
}
