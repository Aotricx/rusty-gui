//! Zero-dependency clipboard abstraction (in-memory backend for tests, native OS backends).

#[cfg(target_os = "macos")]
pub mod macos;
pub mod memory;
#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
pub mod x11;

use crate::error::ClipboardError;

pub use memory::MemoryClipboard;

/// Platform-agnostic plain-text clipboard interface.
pub trait Clipboard {
    /// Reads plain UTF-8 text from the clipboard, returning `Ok(None)` when empty or non-text.
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError>;

    /// Replaces the clipboard contents with `text`.
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError>;

    /// Replaces the clipboard contents with a password, key or code. Where the platform has a
    /// convention for it, the content is marked so clipboard managers do not keep a copy.
    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.write_text(text)
    }

    /// Reads the HTML flavor of the clipboard, `Ok(None)` when it has none.
    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(None)
    }

    /// Replaces the clipboard with `text` and, where the backend can, an HTML flavor of it.
    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        let _ = html;
        self.write_text(text)
    }

    /// Reads an image from the clipboard as PNG-encoded bytes, returning `Ok(None)` when the
    /// clipboard holds no image. Backends without image support return `Ok(None)`.
    fn read_image(&mut self) -> Result<Option<Vec<u8>>, ClipboardError> {
        Ok(None)
    }

    /// Replaces the clipboard contents with the PNG-encoded image in `png`.
    /// Backends without image support return [`ClipboardError::Unavailable`].
    fn write_image(&mut self, png: &[u8]) -> Result<(), ClipboardError> {
        let _ = png;
        Err(ClipboardError::Unavailable(
            "image clipboard is not supported by this backend".to_string(),
        ))
    }
}

/// The eight-byte signature every PNG stream starts with.
pub(crate) const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Default system clipboard for the current target platform.
///
/// On macOS this delegates to AppKit's `NSPasteboard.generalPasteboard` via zero-dependency
/// Objective-C FFI, on Windows `OpenClipboard` with `CF_UNICODETEXT`, and on desktop Unix the
/// X11 `CLIPBOARD` selection (text only; X11 needs a display, so use [`MemoryClipboard`] in
/// headless tests). Other targets fall back to [`MemoryClipboard`].
#[derive(Debug, Default)]
pub struct SystemClipboard {
    #[cfg(target_os = "macos")]
    inner: macos::MacOsClipboard,
    #[cfg(target_os = "windows")]
    inner: windows::WindowsClipboard,
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    inner: x11::X11Clipboard,
    #[cfg(any(target_os = "ios", target_os = "android", not(any(unix, windows))))]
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
        #[cfg(target_os = "windows")]
        {
            Self {
                inner: windows::WindowsClipboard,
            }
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            Self {
                inner: x11::X11Clipboard::new(),
            }
        }
        #[cfg(any(target_os = "ios", target_os = "android", not(any(unix, windows))))]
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
        let taken = crate::platform::portable::write_clipboard(text);
        // Here the inner clipboard is private memory, so a copy the host did not take never
        // reached the system and must not report success.
        #[cfg(any(target_os = "ios", target_os = "android", not(any(unix, windows))))]
        {
            self.inner.write_text(text)?;
            if taken {
                Ok(())
            } else {
                Err(ClipboardError::Unavailable(
                    "the system clipboard can only be written from a user gesture".to_string(),
                ))
            }
        }
        #[cfg(not(any(target_os = "ios", target_os = "android", not(any(unix, windows)))))]
        {
            if taken {
                return Ok(());
            }
            self.inner.write_text(text)
        }
    }

    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        if crate::platform::portable::write_clipboard(text) {
            return Ok(());
        }
        self.inner.write_secret(text)
    }

    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        self.inner.read_html()
    }

    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        // A portable host carries plain text only.
        if crate::platform::portable::write_clipboard(text) {
            return Ok(());
        }
        self.inner.write_rich(text, html)
    }

    fn read_image(&mut self) -> Result<Option<Vec<u8>>, ClipboardError> {
        self.inner.read_image()
    }

    fn write_image(&mut self, png: &[u8]) -> Result<(), ClipboardError> {
        self.inner.write_image(png)
    }
}
