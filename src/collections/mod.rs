//! In-house persistent collections: the [`SumTree`] B+tree with monoidal
//! summaries and the chunked UTF-8 [`Rope`] built on top of it.
pub mod rope;
pub mod sum_tree;

pub use rope::{ByteOffset, CharOffset, LineIndex, Rope, TextPoint, TextSummary, Utf16Offset};
pub use sum_tree::{Bias, Cursor, Dimension, Item, SumTree, Summary};
