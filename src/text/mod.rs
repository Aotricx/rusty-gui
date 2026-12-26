//! Shared text layout, wrapping, Unicode/word segmentation, selection, editing, and undo history.

pub(crate) mod arabic;
pub mod bidi;
pub mod buffer;
pub mod editor;
pub mod history;
pub mod layout;
pub mod line_cache;
mod marks;
pub mod segmentation;
mod unicode_tables;

pub use bidi::Direction;
pub use buffer::TextBuffer;
pub use editor::{Composition, Edit, EditorState, Movement, Selection};
pub use history::{DEFAULT_MAX_HISTORY, EditKind, History, Transaction};
pub use layout::{Affinity, StyleRun, TextLayout, TextLine, TextPiece, TextPosition, WrapMode};
pub use line_cache::{LineCacheStats, LineLayoutCache, with_shared_line_cache};
pub use marks::{mark_color, mark_selection};
pub(crate) use segmentation::common_ends;
pub use segmentation::{
    clamp_to_char_boundary, clamp_to_grapheme_boundary, is_grapheme_boundary, line_range_at,
    next_grapheme, next_word, prev_grapheme, prev_word, word_range_at,
};
