//! A dependency-free Markdown subset and lexical highlighting for code fences.
pub mod highlight;
pub mod parser;

pub use highlight::{HighlightSpan, Language, TokenKind, highlight, highlight_line, token_color};
pub use parser::{Alignment, Block, Document, Inline, ListItem, parse};
