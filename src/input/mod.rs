//! Hit testing, pointer capture, focus management, cursor negotiation, and action/keymap routing.

mod action;
mod capture;
mod cursor;
mod focus;
mod hit_test;
mod keymap;
mod router;

pub use action::{ActionId, dispatch_action_chain};
pub use capture::CaptureManager;
pub use cursor::CursorIcon;
pub use focus::{FocusManager, FocusableEntry};
pub use hit_test::{HitBehavior, HitTestIndex, Hitbox};
pub use keymap::{KeyChord, Keymap};
pub use router::{RouteItem, Router};

mod text;
#[cfg(target_os = "macos")]
pub(crate) use text::query_document;
pub use text::{
    Composition, committed_text, editing_shortcut, set_ime_document, utf8_to_utf16, utf16_to_utf8,
};
