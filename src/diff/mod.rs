//! Text diffing: a Myers engine, intra-line ranges, a display model with hunks and
//! folds, and a unified-patch parser.

mod engine;
mod model;
mod patch;
mod place;

pub use engine::{Change, diff_slices, intra_line};
pub use model::{DiffLayout, DiffModel, DiffOptions, DisplayMap, LineRef, Row};
pub use patch::{FilePatch, parse_patch};
pub use place::DiffPosition;
pub(crate) use place::{MOST_MARKS, Mark, marks_from, row_for, surviving};
