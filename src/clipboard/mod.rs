//! Zero-dependency clipboard abstraction (in-memory backend for tests, native OS backends).

#[cfg(target_os = "macos")]
pub mod macos;
pub mod memory;

use crate::error::ClipboardError;

pub use memory::MemoryClipboard;

/// Platform-agnostic plain-text clipboard interface.
pub trait Clipboard {
    /// Reads plain UTF-8 text from the clipboard, returning `Ok(None)` when empty or non-text.
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError>;

    /// Replaces the clipboard contents with `text`.
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// Default system clipboard for the current target platform.
///
/// On macOS this delegates to AppKit's `NSPasteboard.generalPasteboard` via zero-dependency
/// Objective-C FFI. On other platforms it falls back cleanly to [`MemoryClipboard`].
#[derive(Debug, Default)]
pub struct SystemClipboard {
    #[cfg(target_os = "macos")]
    inner: macos::MacOsClipboard,
    #[cfg(not(target_os = "macos"))]
    inner: MemoryClipboard,
}

impl SystemClipboard {
    /// Creates a new `SystemClipboard` instance.
    #[must_use]
    pub const fn new() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self {
                inner: macos::MacOsClipboard::new(),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self {
                inner: MemoryClipboard::new(),
            }
        }
    }
}

impl Clipboard for SystemClipboard {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        if let Some(value) = crate::platform::portable::read_clipboard() {
            return Ok(value);
        }
        self.inner.read_text()
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        if crate::platform::portable::write_clipboard(text) {
            return Ok(());
        }
        self.inner.write_text(text)
    }
}
