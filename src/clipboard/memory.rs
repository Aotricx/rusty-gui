//! Deterministic in-memory clipboard backend for headless hosts and tests.

use crate::clipboard::Clipboard;
use crate::error::ClipboardError;

/// In-memory [`Clipboard`] implementation storing an optional UTF-8 string.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryClipboard {
    text: Option<String>,
    image: Option<Vec<u8>>,
}

impl MemoryClipboard {
    /// Creates an empty `MemoryClipboard`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            text: None,
            image: None,
        }
    }

    /// Creates a `MemoryClipboard` pre-populated with `text`.
    #[must_use]
    pub fn with_text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            image: None,
        }
    }

    /// Clears any stored clipboard text.
    pub fn clear(&mut self) {
        self.text = None;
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
        self.image = None;
        Ok(())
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
        Ok(())
    }
}
