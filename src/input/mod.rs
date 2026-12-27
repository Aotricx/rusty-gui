//! Hit testing, pointer capture, focus management, cursor negotiation, and action/keymap routing.

mod action;
mod bindings;
mod capture;
mod cursor;
mod focus;
mod gesture;
mod hit_test;
mod key_context;
mod keymap;
mod keystroke;
pub(crate) mod marks;
pub(crate) mod physical;
mod pointer;
pub(crate) mod ring;
mod router;
mod swipe;

pub use action::{ActionId, dispatch_action_chain};
pub use bindings::{
    BindingTarget, DispatchOutcome, DispatchResult, FocusNode, FocusPath, KeyBinding, KeyBindings,
    KeyDispatcher, Resolution,
};
pub use capture::CaptureManager;
pub use cursor::CursorIcon;
pub use focus::{FocusManager, FocusableEntry, GroupOrientation};
pub use gesture::{GestureConfig, GestureRecognizer};
pub use hit_test::{HitBehavior, HitTestIndex, Hitbox};
pub use key_context::{ContextPredicate, KeyContext, Os};
pub use keymap::{KeyChord, Keymap};
pub use keystroke::{Keystroke, format_keystrokes, parse_keystrokes, parse_keystrokes_for};
pub use pointer::{PointerInfo, PointerKind, pointer_info, with_pointer_info};
pub(crate) use pointer::{StillPress, finger_slop};
pub(crate) use pointer::{pen, set_pen};
pub use router::{RouteItem, Router};
pub use swipe::{Swipe, SwipeDirection, SwipeEvent};

mod text;
pub use physical::{shortcut_character, us_character, us_character_mac};
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) use text::query_caret;
#[cfg(target_os = "macos")]
pub(crate) use text::query_document;
pub use text::{
    Composition, TextKind, committed_text, editing_shortcut, set_ime_document, set_ime_kind,
    set_ime_secret, utf8_to_utf16, utf16_to_utf8,
};
pub(crate) use text::{EditorPart, focused_editor, note_editor, query_editor, set_editor_document};

/// The control in `widget` that has the keyboard, as screen readers are told: the field that is
/// typed into, or the one with the focus ring in a frame drawn now. `None` when nobody could say
/// where the keyboard is.
///
/// A program asks this after a press, to give the keyboard a place when the control that had it is
/// gone. It draws a frame that nobody sees, so do not ask on every frame.
#[must_use]
pub fn focused_control(
    widget: &dyn crate::Widget,
    layout: &crate::LayoutNode,
    ctx: &crate::UiContext<'_>,
) -> Option<crate::WidgetId> {
    crate::platform::HostInput::shown_focus(widget, layout, ctx)
}
