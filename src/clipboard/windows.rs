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

/// The Windows system clipboard (plain text).
#[derive(Debug, Default)]
pub struct WindowsClipboard;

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
        let mut units: Vec<u16> = text.encode_utf16().collect();
        units.push(0);
        let bytes = units.len() * 2;
        let _open = Open::acquire()?;
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if mem.is_null() {
                return Err(ClipboardError::Failed("out of memory".into()));
            }
            let dst = GlobalLock(mem).cast::<u16>();
            if dst.is_null() {
                GlobalFree(mem);
                return Err(ClipboardError::Failed(
                    "cannot lock clipboard memory".into(),
                ));
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
            GlobalUnlock(mem);
            EmptyClipboard();
            // On success the system owns the block; on failure it is still ours.
            if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
                GlobalFree(mem);
                return Err(ClipboardError::Failed("SetClipboardData failed".into()));
            }
        }
        Ok(())
    }
}
