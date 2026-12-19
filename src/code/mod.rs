//! Text model behind the code editor and viewers: a line-indexed document,
//! a monospace cell grid with soft wrapping, multi-cursor editing with undo,
//! and find/replace.

mod document;
mod find;
mod grid;
mod model;

pub use document::{Document, Edited};
pub use find::{Finder, FindOptions};
pub use grid::{WrapMap, byte_at_col, wrap_breaks, char_cols, col_of_byte, expand_tabs, line_cols};
pub use model::{CodeModel, Movement, RowMap, Selection};
