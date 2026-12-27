//! A dependency-free Markdown subset and lexical highlighting for code fences.
pub mod highlight;
pub(crate) mod html;
mod inline;
pub mod parser;
mod plain;

pub use highlight::{HighlightSpan, Language, TokenKind, highlight, highlight_line, token_color};
pub(crate) use parser::Stream;
pub use parser::{Alignment, Block, Document, Flavor, Inline, ListItem, parse, parse_as};
