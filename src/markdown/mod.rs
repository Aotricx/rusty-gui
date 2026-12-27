//! A dependency-free Markdown subset and lexical highlighting for code fences.
pub mod highlight;
pub(crate) mod html;
mod inline;
pub mod parser;
mod source_blocks;

pub use highlight::{HighlightSpan, Language, TokenKind, highlight, highlight_line, token_color};
pub(crate) use parser::Stream;
pub use parser::{Alignment, Block, Document, Flavor, Inline, ListItem, parse, parse_as};
pub use source_blocks::{SourceBlock, SourceBlocks, SourceEdit, SourceKind};
