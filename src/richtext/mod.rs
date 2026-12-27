//! Rich text documents for editors: model, editing commands, Markdown and HTML.
pub mod doc;
pub mod editor;
pub mod html;
pub mod markdown;
pub mod plain;
pub mod prosemirror;

pub use doc::{Block, BlockKind, Doc, MAX_INDENT, Mark, Marks, Pos, Run};
pub use editor::{ClearScope, Editor, FormatState, Selection};
pub use markdown::ImageSyntax;

/// Longest link or picture address a document keeps.
const MAX_URL: usize = 8 * 1024;

/// The one rule for addresses in a document, applied by every reader and by the HTML writer:
/// spaces are percent-encoded and the result must pass [`crate::untrusted::is_safe_link`].
fn safe_url(url: &str) -> Option<String> {
    let url = url.trim_matches([' ', '\t', '\r', '\n']);
    if url.len() > MAX_URL {
        return None;
    }
    let url = url.replace(' ', "%20");
    crate::untrusted::is_safe_link(&url).then_some(url)
}
