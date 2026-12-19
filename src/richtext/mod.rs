//! Rich text documents for editors: model, editing commands, Markdown and HTML.
pub mod doc;
pub mod editor;
pub mod html;
pub mod markdown;
pub mod prosemirror;

pub use doc::{Block, BlockKind, Doc, MAX_INDENT, Mark, Marks, Pos, Run};
pub use editor::{Editor, Selection};
pub use markdown::ImageSyntax;
