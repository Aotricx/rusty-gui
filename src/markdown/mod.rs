//! A dependency-free Markdown subset and lexical highlighting for code fences.
mod block_edit;
mod format_edit;
pub mod highlight;
pub(crate) mod html;
mod inline;
pub mod parser;
mod plain;
mod source_blocks;

pub use block_edit::BlockEdit;
pub use format_edit::{FormatEdit, FormatStyle};
pub use highlight::{HighlightSpan, Language, TokenKind, highlight, highlight_line, token_color};
pub(crate) use parser::Stream;
pub use parser::{Alignment, Block, Document, Flavor, Inline, ListItem, parse, parse_as};
pub use source_blocks::{SourceBlock, SourceBlocks, SourceEdit, SourceKind};
