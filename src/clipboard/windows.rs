//! The Windows clipboard: text, HTML, pictures and files through `OpenClipboard`.

use crate::clipboard::windows_formats::{
    dib_of_image, file_list, html_format, html_fragment, image_of_dib,
};
use crate::clipboard::{Clipboard, PNG_SIGNATURE};
use crate::error::ClipboardError;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::time::Duration;

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: isize,
        menu: isize,
        instance: isize,
        param: *const c_void,
    ) -> isize;
    fn DestroyWindow(hwnd: isize) -> i32;
    fn OpenClipboard(owner: Handle) -> i32;
    #[cfg(test)]
    fn GetOpenClipboardWindow() -> Handle;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(format: u32) -> Handle;
    fn SetClipboardData(format: u32, data: Handle) -> Handle;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
    fn GlobalFree(mem: Handle) -> Handle;
    fn GlobalLock(mem: Handle) -> *mut c_void;
    fn GlobalUnlock(mem: Handle) -> i32;
    fn GlobalSize(mem: Handle) -> usize;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragQueryFileW(drop: Handle, index: u32, path: *mut u16, room: u32) -> u32;
}

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const GMEM_MOVEABLE: u32 = 2;

/// The formats that keep a secret out of clipboard managers, the clipboard history and the
/// clipboard shared between a person's machines. Each holds a `DWORD` of zero.
const SECRET_FORMATS: [&str; 3] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "CanIncludeInClipboardHistory",
    "CanUploadToCloudClipboard",
];

/// The Windows system clipboard.
#[derive(Debug, Default)]
pub struct WindowsClipboard;

impl WindowsClipboard {
    /// Creates a clipboard; each call opens and closes the system one.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

/// A movable global block this process still owns.
struct Block(Handle);

impl Block {
    fn new(bytes: &[u8]) -> Result<Self, ClipboardError> {
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()));
            if block.0.is_null() {
                return Err(ClipboardError::Failed("out of memory".into()));
            }
            let dst = GlobalLock(block.0).cast::<u8>();
            if dst.is_null() {
                return Err(ClipboardError::Failed(
                    "cannot lock clipboard memory".into(),
                ));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
            GlobalUnlock(block.0);
            Ok(block)
        }
    }

    /// Puts the block on the open clipboard. On success the system owns it.
    fn place(self, format: u32) -> Result<(), ClipboardError> {
        if unsafe { SetClipboardData(format, self.0) }.is_null() {
            return Err(ClipboardError::Failed("SetClipboardData failed".into()));
        }
        std::mem::forget(self);
        Ok(())
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { GlobalFree(self.0) };
        }
    }
}

/// The marks of a secret, ready to place.
fn secret_marks() -> Result<Vec<(u32, Block)>, ClipboardError> {
    SECRET_FORMATS
        .iter()
        .map(|name| {
            let format = named_format(name).ok_or_else(|| {
                ClipboardError::Failed("could not mark the clipboard content as secret".into())
            })?;
            Ok((format, Block::new(&0_u32.to_ne_bytes())?))
        })
        .collect()
}

/// The number of a format that has a name, the same in every program.
pub(crate) fn named_format(name: &str) -> Option<u32> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: the name ends with a zero.
    let format = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
    (format != 0).then_some(format)
}

/// Replaces the clipboard with `blocks`, which stand for one thing in several forms. It stays open
/// throughout, so no program sees a secret whose marks, which go first, are not there yet.
fn replace(blocks: Vec<(u32, Block)>) -> Result<(), ClipboardError> {
    let _open = Open::acquire()?;
    if unsafe { EmptyClipboard() } == 0 {
        return Err(ClipboardError::Failed("EmptyClipboard failed".into()));
    }
    blocks
        .into_iter()
        .try_for_each(|(format, block)| block.place(format))
}

fn text_block(text: &str) -> Result<(u32, Block), ClipboardError> {
    // CF_UNICODETEXT ends at the first zero. Fail before replacing the old
    // clipboard, so a cut keeps the entire selection in the document.
    if text.contains('\0') {
        return Err(ClipboardError::Failed(
            "Windows clipboard text cannot contain a null character".into(),
        ));
    }
    let bytes: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_ne_bytes)
        .collect();
    Ok((CF_UNICODETEXT, Block::new(&bytes)?))
}

/// The bytes of a global block somebody else owns.
pub(crate) fn copy_block(handle: Handle) -> Option<Vec<u8>> {
    if handle.is_null() {
        return None;
    }
    // SAFETY: the caller holds the clipboard or the medium the block belongs to, and the bytes are
    // copied before it is unlocked.
    unsafe {
        let size = GlobalSize(handle);
        let start = GlobalLock(handle).cast::<u8>();
        if start.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(start, size).to_vec();
        GlobalUnlock(handle);
        Some(bytes)
    }
}

/// UTF-16 up to its zero.
pub(crate) fn text_of(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|b| u16::from_ne_bytes([b[0], b[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// The paths of an `HDROP`, which stays with its owner.
pub(crate) fn files_of(drop: Handle) -> Vec<PathBuf> {
    // SAFETY: every path is written into a buffer of the length the system asked for.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
        (0..count)
            .filter_map(|index| {
                let length = DragQueryFileW(drop, index, std::ptr::null_mut(), 0);
                let mut path = vec![0_u16; length as usize + 1];
                let read = DragQueryFileW(drop, index, path.as_mut_ptr(), length + 1);
                (read > 0).then(|| OsString::from_wide(&path[..read as usize]).into())
            })
            .collect()
    }
}

/// The picture of a format as PNG, and whether there was one. `take` gives the bytes of a format.
pub(crate) fn picture(take: impl Fn(u32) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let png = named_format("PNG").and_then(&take);
    if let Some(mut png) = png.filter(|png| png.starts_with(&PNG_SIGNATURE)) {
        // The memory is a little larger than the picture.
        if let Some(end) = png.windows(4).rposition(|w| w == b"IEND") {
            png.truncate(end + 8);
        }
        return Some(png);
    }
    let image = image_of_dib(&take(CF_DIB)?)?;
    crate::png::try_encode_png(image.width(), image.height(), image.rgba()).ok()
}

/// Holds the clipboard open; another process may have it, so opening retries briefly.
struct Open(isize);

impl Open {
    fn acquire() -> Result<Self, ClipboardError> {
        // EmptyClipboard needs a real owner even on a worker thread. Use the system
        // STATIC class with HWND_MESSAGE, so no application callback is involved.
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let owner = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                -3,
                0,
                0,
                std::ptr::null(),
            )
        };
        if owner == 0 {
            return Err(ClipboardError::Failed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        Self::with_owner(owner)
    }

    fn with_owner(owner: isize) -> Result<Self, ClipboardError> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(owner as Handle) } != 0 {
                return Ok(Self(owner));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if owner != 0 {
            unsafe { DestroyWindow(owner) };
        }
        Err(ClipboardError::Failed(
            "the clipboard is held by another program".into(),
        ))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
        // All formats are rendered eagerly and stay with the system after close.
        if self.0 != 0 {
            unsafe { DestroyWindow(self.0) };
        }
    }
}

/// The bytes of `format` on the open clipboard.
fn take(format: u32) -> Option<Vec<u8>> {
    copy_block(unsafe { GetClipboardData(format) })
}

impl Clipboard for WindowsClipboard {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        let _open = Open::with_owner(0)?;
        Ok(take(CF_UNICODETEXT).map(|bytes| text_of(&bytes)))
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        replace(vec![text_block(text)?])
    }

    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        let mut blocks = secret_marks()?;
        blocks.push(text_block(text)?);
        replace(blocks)
    }

    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        let _open = Open::with_owner(0)?;
        let html = named_format("HTML Format").and_then(take);
        Ok(html.and_then(|bytes| html_fragment(&bytes)))
    }

    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        let mut blocks = vec![text_block(text)?];
        if let Some(format) = named_format("HTML Format") {
            blocks.push((format, Block::new(&html_format(html))?));
        }
        replace(blocks)
    }

    fn read_image(&mut self) -> Result<Option<Vec<u8>>, ClipboardError> {
        let _open = Open::with_owner(0)?;
        Ok(picture(take))
    }

    fn write_image(&mut self, png: &[u8]) -> Result<(), ClipboardError> {
        let image = crate::image::decode_png(png)
            .map_err(|_| ClipboardError::Failed("the picture cannot be read".into()))?;
        let mut blocks = Vec::new();
        if let Some(format) = named_format("PNG") {
            blocks.push((format, Block::new(png)?));
        }
        blocks.push((CF_DIB, Block::new(&dib_of_image(&image))?));
        replace(blocks)
    }

    fn read_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        let _open = Open::with_owner(0)?;
        let drop = unsafe { GetClipboardData(CF_HDROP) };
        Ok(if drop.is_null() {
            Vec::new()
        } else {
            files_of(drop)
        })
    }

    fn write_files(&mut self, files: &[PathBuf]) -> Result<(), ClipboardError> {
        let list = file_list(files, |path| path.as_os_str().encode_wide().collect());
        let paths: Vec<_> = files.iter().map(|f| f.to_string_lossy()).collect();
        let mut blocks = vec![(CF_HDROP, Block::new(&list)?)];
        // Copied and not cut, so a file manager keeps the original.
        if let Some(format) = named_format("Preferred DropEffect") {
            blocks.push((format, Block::new(&1_u32.to_ne_bytes())?));
        }
        blocks.push(text_block(&paths.join("\r\n"))?);
        replace(blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires exclusive access to a disposable Windows clipboard"]
    fn copying_without_an_app_window_still_has_an_owner() {
        // Only open and close. Never empty or read the system clipboard in CI.
        let Ok(_open) = Open::acquire() else {
            panic!("could not open the clipboard");
        };
        assert!(!unsafe { GetOpenClipboardWindow() }.is_null());
    }

    #[test]
    fn cutting_text_must_not_lose_everything_after_a_null() {
        // Exercise the write preparation without replacing the test runner's clipboard.
        assert!(text_block("before\0after").is_err());
        assert!(text_block("before🙂after").is_ok());
    }

    // Registering formats does not touch the clipboard of the person running the tests.
    #[test]
    fn a_secret_carries_every_mark_with_a_zero_value() {
        let Ok(marks) = secret_marks() else {
            panic!("the formats must register");
        };
        assert_eq!(marks.len(), SECRET_FORMATS.len());
        for (format, mark) in &marks {
            assert!(*format >= 0xC000, "{format:#x} is not a registered format");
            let value = unsafe { GlobalLock(mark.0).cast::<u32>().read() };
            unsafe { GlobalUnlock(mark.0) };
            assert_eq!(value, 0);
        }
    }

    /// One picture, one page and one file, there and back.
    #[test]
    #[ignore = "replaces the clipboard of whoever runs it"]
    fn everything_copied_comes_back() {
        let mut clipboard = WindowsClipboard::new();
        let image = crate::image::ImageData::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255])
            .unwrap_or_else(|| panic!("a picture"));
        let png = crate::png::encode_png(2, 1, image.rgba());
        assert!(clipboard.write_image(&png).is_ok());
        assert_eq!(clipboard.read_image().ok().flatten(), Some(png));
        // As a program that knows no PNG copies it.
        let dib = Block::new(&dib_of_image(&image)).and_then(|b| replace(vec![(CF_DIB, b)]));
        assert!(dib.is_ok());
        let back = clipboard.read_image().ok().flatten().unwrap_or_default();
        let back = crate::image::decode_png(&back).ok();
        assert_eq!(back.as_ref().map(|i| i.rgba()), Some(image.rgba()));

        assert!(clipboard.write_rich("größer", "<b>größer</b>").is_ok());
        assert_eq!(clipboard.read_text().ok().flatten(), Some("größer".into()));
        let html = clipboard.read_html().ok().flatten();
        assert_eq!(html, Some("<b>größer</b>".into()));

        let files = vec![PathBuf::from("C:\\Übung 1\\ä b.txt")];
        assert!(clipboard.write_files(&files).is_ok());
        assert_eq!(clipboard.read_files().ok(), Some(files));
    }
}
