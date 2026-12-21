//! Windows clipboard text through `OpenClipboard` and `CF_UNICODETEXT`.

use crate::clipboard::Clipboard;
use crate::error::ClipboardError;
use std::ffi::c_void;
use std::time::Duration;

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(owner: Handle) -> i32;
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

const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 2;

/// The formats that keep a secret out of clipboard managers, the clipboard history and the
/// clipboard shared between a person's machines. Each holds a `DWORD` of zero.
const SECRET_FORMATS: [&str; 3] = [
    "ExcludeClipboardContentFromMonitorProcessing",
    "CanIncludeInClipboardHistory",
    "CanUploadToCloudClipboard",
];

/// The Windows system clipboard (plain text).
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
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            match unsafe { RegisterClipboardFormatW(wide.as_ptr()) } {
                0 => Err(ClipboardError::Failed(
                    "could not mark the clipboard content as secret".into(),
                )),
                format => Ok((format, Block::new(&0_u32.to_ne_bytes())?)),
            }
        })
        .collect()
}

/// Replaces the clipboard with `text`. The marks go first and the clipboard stays open
/// throughout, so no program sees a secret without them.
fn replace_text(text: &str, marks: Vec<(u32, Block)>) -> Result<(), ClipboardError> {
    let bytes: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_ne_bytes)
        .collect();
    let value = Block::new(&bytes)?;
    let _open = Open::acquire()?;
    unsafe { EmptyClipboard() };
    for (format, mark) in marks {
        mark.place(format)?;
    }
    value.place(CF_UNICODETEXT)
}

/// Holds the clipboard open; another process may have it, so opening retries briefly.
struct Open;

impl Open {
    fn acquire() -> Result<Self, ClipboardError> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err(ClipboardError::Failed(
            "the clipboard is held by another program".into(),
        ))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

impl Clipboard for WindowsClipboard {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        let _open = Open::acquire()?;
        let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
        if handle.is_null() {
            return Ok(None);
        }
        let size = unsafe { GlobalSize(handle) } / 2;
        let ptr = unsafe { GlobalLock(handle) }.cast::<u16>();
        if ptr.is_null() {
            return Err(ClipboardError::Failed(
                "cannot lock the clipboard data".into(),
            ));
        }
        // The block holds a NUL terminated UTF-16 string of at most `size` units.
        let units = unsafe { std::slice::from_raw_parts(ptr, size) };
        let end = units.iter().position(|u| *u == 0).unwrap_or(size);
        let text = String::from_utf16_lossy(&units[..end]);
        unsafe { GlobalUnlock(handle) };
        Ok(Some(text))
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        replace_text(text, Vec::new())
    }

    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        replace_text(text, secret_marks()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
