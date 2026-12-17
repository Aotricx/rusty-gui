//! Deterministic in-memory clipboard backend for headless hosts and tests.

use crate::clipboard::Clipboard;
use crate::error::ClipboardError;

/// In-memory [`Clipboard`] implementation storing an optional UTF-8 string.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryClipboard {
    text: Option<String>,
}

impl MemoryClipboard {
    /// Creates an empty `MemoryClipboard`.
    #[must_use]
    pub const fn new() -> Self {
        Self { text: None }
    }

    /// Creates a `MemoryClipboard` pre-populated with `text`.
    #[must_use]
    pub fn with_text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
        }
    }

    /// Clears any stored clipboard text.
    pub fn clear(&mut self) {
        self.text = None;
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
        Ok(())
    }
}
