//! Deterministic in-memory clipboard backend for headless hosts and tests.

use crate::clipboard::Clipboard;
use crate::error::ClipboardError;

/// In-memory [`Clipboard`] implementation storing an optional UTF-8 string.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryClipboard {
    text: Option<String>,
    html: Option<String>,
    image: Option<Vec<u8>>,
    selection: Option<String>,
}

impl MemoryClipboard {
    /// Creates an empty `MemoryClipboard`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            text: None,
            html: None,
            image: None,
            selection: None,
        }
    }

    /// Creates a `MemoryClipboard` pre-populated with `text`.
    #[must_use]
    pub fn with_text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            html: None,
            image: None,
            selection: None,
        }
    }

    /// Clears any stored clipboard text.
    pub fn clear(&mut self) {
        self.text = None;
        self.html = None;
        self.image = None;
    }

    /// Returns a borrowed view of the stored text, if any.
    #[must_use]
    pub fn as_deref(&self) -> Option<&str> {
        self.text.as_deref()
    }
}

impl Clipboard for MemoryClipboard {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(self.text.clone())
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.text = Some(text.to_string());
        self.html = None;
        self.image = None;
        Ok(())
    }

    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(self.html.clone())
    }

    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        self.write_text(text)?;
        self.html = Some(html.to_string());
        Ok(())
    }

    fn offer_selection(&mut self, text: &str) {
        self.selection = Some(text.to_string());
    }

    fn read_selection(&mut self) -> Option<String> {
        self.selection.clone()
    }

    fn read_image(&mut self) -> Result<Option<Vec<u8>>, ClipboardError> {
        Ok(self.image.clone())
    }

    fn write_image(&mut self, png: &[u8]) -> Result<(), ClipboardError> {
        if !png.starts_with(&super::PNG_SIGNATURE) {
            return Err(ClipboardError::Failed(
                "clipboard image is not PNG data".to_string(),
            ));
        }
        self.image = Some(png.to_vec());
        self.text = None;
        self.html = None;
        Ok(())
    }
}
