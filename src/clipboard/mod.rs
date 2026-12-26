//! Zero-dependency clipboard abstraction (in-memory backend for tests, native OS backends).

#[cfg(target_os = "macos")]
pub mod macos;
pub mod memory;
#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod windows_formats;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
pub mod x11;

use crate::error::ClipboardError;
use std::path::PathBuf;

pub use memory::MemoryClipboard;

/// Platform-agnostic plain-text clipboard interface.
pub trait Clipboard {
    /// Reads plain UTF-8 text from the clipboard, returning `Ok(None)` when empty or non-text.
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError>;

    /// Replaces the clipboard contents with `text`.
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError>;

    /// Replaces the clipboard contents with a password, key or code, marked so clipboard
    /// managers do not keep a copy. macOS, Windows and X11 have such a mark. The browser and
    /// phone hosts carry plain text only, so there this is [`Clipboard::write_text`].
    ///
    /// The mark is a request that well-behaved programs honour, not a protection: any program
    /// can still read the text until something replaces it.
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

    /// The files copied in a file manager. Empty when there are none and on backends that do not
    /// read them: X11 and Windows do.
    fn read_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        Ok(Vec::new())
    }

    /// Replaces the clipboard with `files`, for pasting them in a file manager. Backends without
    /// file support copy the paths as text.
    fn write_files(&mut self, files: &[PathBuf]) -> Result<(), ClipboardError> {
        let paths: Vec<_> = files.iter().map(|f| f.to_string_lossy()).collect();
        self.write_text(&paths.join("\n"))
    }

    /// Offers `text`, which the person just marked with the pointer, to a middle click in any
    /// program. Copying stays separate. Only X11 has this habit, elsewhere nothing happens.
    fn offer_selection(&mut self, text: &str) {
        let _ = text;
    }

    /// The text marked last in any program, for a middle click. Always `None` where a middle
    /// click does not paste.
    fn read_selection(&mut self) -> Option<String> {
        None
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
/// Objective-C FFI, on Windows `OpenClipboard`, and on desktop Unix the
/// X11 `CLIPBOARD` selection (X11 needs a display, so use [`MemoryClipboard`] in
/// headless tests). Other targets fall back to [`MemoryClipboard`].
#[derive(Debug, Default)]
pub struct SystemClipboard {
    inner: Native,
}

impl SystemClipboard {
    /// Creates a new `SystemClipboard` instance.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            inner: Native::new(),
        }
    }
}

#[cfg(target_os = "macos")]
type Native = macos::MacOsClipboard;
#[cfg(target_os = "windows")]
type Native = windows::WindowsClipboard;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
type Native = x11::X11Clipboard;
#[cfg(any(target_os = "ios", target_os = "android", not(any(unix, windows))))]
type Native = MemoryClipboard;

impl SystemClipboard {
    /// Every write goes through here: `text` to a portable host that takes it, otherwise
    /// `write` to the native clipboard.
    fn write_with(
        &mut self,
        text: &str,
        write: impl FnOnce(&mut Native) -> Result<(), ClipboardError>,
    ) -> Result<(), ClipboardError> {
        let taken = crate::platform::portable::write_clipboard(text);
        // Here the inner clipboard is private memory, so a copy the host did not take never
        // reached the system and must not report success.
        #[cfg(any(target_os = "ios", target_os = "android", not(any(unix, windows))))]
        {
            write(&mut self.inner)?;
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
            write(&mut self.inner)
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
        self.write_with(text, |inner| inner.write_text(text))
    }

    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.write_with(text, |inner| inner.write_secret(text))
    }

    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        self.inner.read_html()
    }

    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        self.write_with(text, |inner| inner.write_rich(text, html))
    }

    fn read_image(&mut self) -> Result<Option<Vec<u8>>, ClipboardError> {
        self.inner.read_image()
    }

    fn write_image(&mut self, png: &[u8]) -> Result<(), ClipboardError> {
        self.inner.write_image(png)
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn offer_selection(&mut self, text: &str) {
        if !text.is_empty() {
            self.inner.offer_selection(text);
        }
    }

    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn read_selection(&mut self) -> Option<String> {
        self.inner.read_selection().filter(|text| !text.is_empty())
    }

    fn read_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        self.inner.read_files()
    }

    fn write_files(&mut self, files: &[PathBuf]) -> Result<(), ClipboardError> {
        let paths: Vec<_> = files.iter().map(|f| f.to_string_lossy()).collect();
        self.write_with(&paths.join("\n"), |inner| inner.write_files(files))
    }
}
