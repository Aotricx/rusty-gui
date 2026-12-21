//! Text model behind the code editor and viewers: a line-indexed document,
//! a monospace cell grid with soft wrapping, multi-cursor editing with undo,
//! and find/replace.

mod document;
mod find;
mod grid;
mod model;

pub use document::{Document, Edited};
pub use find::{FindOptions, Finder};
pub use grid::{WrapMap, byte_at_col, char_cols, col_of_byte, expand_tabs, line_cols, wrap_breaks};
pub(crate) use grid::{advance, byte_at_col_from, cols_after, row_starts};
pub use model::{CodeModel, Movement, RowMap, Selection};
