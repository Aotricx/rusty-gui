//! Input events (pointer, keyboard, text, focus, window resize) and event responses.

use std::ops::Range;
use std::path::PathBuf;

use crate::geometry::{Point, Size};
use crate::input::CursorIcon;

/// Active keyboard modifier flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    /// Shift key held.
    pub shift: bool,
    /// Control key held.
    pub ctrl: bool,
    /// Alt / Option key held.
    pub alt: bool,
    /// Command (macOS) / Super (Linux) / Win key held.
    pub meta: bool,
}

impl Modifiers {
    /// Returns `true` if the platform primary shortcut modifier (`Cmd` on macOS, `Ctrl` elsewhere) is held.
    #[must_use]
    pub const fn primary(self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.meta
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.ctrl
        }
    }
}

/// Mouse or pointer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// Primary (left) button.
    Left,
    /// Secondary (right) button.
    Right,
    /// Middle / wheel button.
    Middle,
}

/// Logical key identifiers used for keyboard navigation and editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Backspace / delete backward.
    Backspace,
    /// Forward delete.
    Delete,
    /// Enter / Return.
    Enter,
    /// Escape.
    Escape,
    /// Tab.
    Tab,
    /// Home.
    Home,
    /// End.
    End,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Left arrow.
    ArrowLeft,
    /// Right arrow.
    ArrowRight,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// A printable character key (used for shortcuts like Cmd+A / Cmd+C).
    Character(char),
    /// Any other unmapped key.
    Unknown,
}

/// Phase of an OS drag-and-drop operation over a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragPhase {
    /// Dragged payload entered the window.
    Enter,
    /// Dragged payload moved inside the window.
    Hover,
    /// Dragged payload left the window without dropping.
    Leave,
    /// Dragged payload was dropped onto the window.
    Drop,
}

/// Payload carried by an OS drag-and-drop operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropPayload {
    /// One or more filesystem paths dropped from the OS.
    Files(Vec<PathBuf>),
    /// Plain UTF-8 text dropped from another application.
    Text(String),
}

/// Input Method Editor (IME) composition lifecycle event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEvent {
    /// An IME composition session started.
    Start,
    /// Updates active preedit (marked) text, optional UTF-8 selection range within `text`,
    /// and optional UTF-8 document replacement range.
    Preedit {
        /// Marked text currently being composed.
        text: String,
        /// Optional caret or selection range inside `text` (UTF-8 byte offsets).
        selection: Option<Range<usize>>,
        /// Optional document range to replace (UTF-8 byte offsets).
        replacement: Option<Range<usize>>,
    },
    /// Commits finalized text from the IME, replacing any active composition or `replacement` range.
    Commit {
        /// Committed UTF-8 text.
        text: String,
        /// Optional document range to replace (UTF-8 byte offsets).
        replacement: Option<Range<usize>>,
    },
    /// Ends the composition session cleanly.
    End,
    /// Cancels the active composition session and restores pre-composition text.
    Cancel,
}

impl Event {
    /// Logical window position carried by pointer-addressed events (move, press, release,
    /// scroll, multi-click, context menu and file drop), or `None` for the rest.
    #[must_use]
    pub fn pointer_position(&self) -> Option<Point> {
        match *self {
            Self::PointerMove(pos)
            | Self::PointerDown { pos, .. }
            | Self::PointerUp { pos, .. }
            | Self::Scroll { pos, .. }
            | Self::MultiClick { pos, .. }
            | Self::ContextMenu { pos }
            | Self::FileDrop { pos, .. } => Some(pos),
            _ => None,
        }
    }
}

/// Platform-neutral UI event dispatched into the widget tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Pointer moved to `pos` in logical window coordinates.
    PointerMove(Point),
    /// Pointer button pressed at `pos`.
    PointerDown {
        /// Logical pointer position.
        pos: Point,
        /// Pressed button.
        button: MouseButton,
        /// Active modifiers.
        modifiers: Modifiers,
    },
    /// Pointer button released at `pos`.
    PointerUp {
        /// Logical pointer position.
        pos: Point,
        /// Released button.
        button: MouseButton,
        /// Active modifiers.
        modifiers: Modifiers,
    },
    /// Multi-click event (`count >= 2`: double-click word select, triple-click line/all select).
    MultiClick {
        /// Logical pointer position.
        pos: Point,
        /// Clicked button.
        button: MouseButton,
        /// Click count (`2` = double-click, `3` = triple-click).
        count: u8,
        /// Active modifiers.
        modifiers: Modifiers,
    },
    /// Mouse wheel or trackpad scroll event in logical pixels.
    Scroll {
        /// Logical pointer position.
        pos: Point,
        /// Horizontal scroll delta (positive scrolls content right / viewport left).
        delta_x: f32,
        /// Vertical scroll delta (positive scrolls down).
        delta_y: f32,
        /// Active modifiers.
        modifiers: Modifiers,
    },
    /// Key pressed.
    KeyDown {
        /// Logical key.
        key: Key,
        /// Active modifiers.
        modifiers: Modifiers,
        /// The key is on the numeric keypad (digits, operators, `Enter`, decimal point).
        /// `key` is the same as for the main block so shortcuts and text entry are unchanged.
        keypad: bool,
    },
    /// Key released.
    KeyUp {
        /// Logical key.
        key: Key,
        /// Active modifiers.
        modifiers: Modifiers,
    },
    /// Committed UTF-8 text input (from keyboard or IME).
    TextInput(String),
    /// Input Method Editor (IME) composition event.
    Ime(ImeEvent),
    /// Context menu requested at `pos` (e.g. secondary click or keyboard context-menu key).
    ContextMenu {
        /// Logical window position for anchoring the menu.
        pos: Point,
    },
    /// Native menu bar, context menu, or tray item was activated by its action ID.
    MenuAction(String),
    /// OS drag-and-drop or file-drop event over the window.
    FileDrop {
        /// Lifecycle phase of the drag.
        phase: DragPhase,
        /// Logical pointer position inside the window.
        pos: Point,
        /// Payload present on `Enter`/`Drop` (when available from the host).
        payload: Option<DropPayload>,
    },
    /// Window or widget gained keyboard focus.
    FocusGained,
    /// Window or widget lost keyboard focus.
    FocusLost,
    /// Viewport resized to new logical dimensions.
    Resize(Size),
    /// Animation / caret tick with elapsed milliseconds.
    Tick {
        /// Elapsed time since previous tick in milliseconds.
        dt_ms: f32,
    },
    /// Another thread woke this window through a `WindowHandle`. Coalesced: one event may
    /// represent many wake requests.
    Wake,
    /// Application-defined event posted from any thread through a `WindowHandle`.
    User(UserEvent),
    /// A non-blocking native file dialog finished.
    FileDialog(FileDialogEvent),
}

/// Application-defined payload carried by [`Event::User`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserEvent {
    /// Application-chosen discriminator.
    pub tag: u64,
    /// Free-form payload.
    pub data: String,
}

/// Identifies one asynchronous file dialog request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DialogRequestId(u64);

impl DialogRequestId {
    /// Allocates a fresh, process-unique request id.
    #[must_use]
    pub fn next() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
    /// Raw numeric value.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// How a native file dialog ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogOutcome {
    /// The user chose one or more paths (exactly one for single-selection kinds).
    Picked(Vec<PathBuf>),
    /// The user cancelled.
    Cancelled,
    /// The dialog could not be shown or read.
    Failed(String),
}

/// Result of an asynchronous file dialog, delivered as [`Event::FileDialog`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogEvent {
    /// Request this result answers.
    pub request: DialogRequestId,
    /// What happened.
    pub outcome: DialogOutcome,
}

/// Result returned by `Widget::handle_event`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventResponse {
    /// `true` if the widget consumed the event.
    pub handled: bool,
    /// `true` if the visual state changed and a repaint is needed.
    pub needs_repaint: bool,
    /// `true` if the widget requests keyboard focus.
    pub request_focus: bool,
    /// `true` if the widget releases keyboard focus.
    pub release_focus: bool,
    /// `true` if the widget requests demand-driven `Event::Tick` frames (e.g. edge-drag
    /// auto-scrolling or active transitions). When `false`, idle windows stop polling frames.
    pub request_tick: bool,
    /// Optional mouse cursor icon requested by the widget under the pointer.
    pub cursor: Option<CursorIcon>,
}

impl EventResponse {
    /// Event was ignored with no visual change.
    pub const IGNORED: Self = Self {
        handled: false,
        needs_repaint: false,
        request_focus: false,
        release_focus: false,
        request_tick: false,
        cursor: None,
    };

    /// Event was consumed and triggers a repaint.
    pub const HANDLED_REPAINT: Self = Self {
        handled: true,
        needs_repaint: true,
        request_focus: false,
        release_focus: false,
        request_tick: false,
        cursor: None,
    };

    /// Merges two responses (logical OR of every boolean flag, preferring a handled cursor).
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        let cursor = if other.handled {
            match other.cursor {
                Some(c) => Some(c),
                None => self.cursor,
            }
        } else {
            match self.cursor {
                Some(c) => Some(c),
                None => other.cursor,
            }
        };
        Self {
            handled: self.handled || other.handled,
            needs_repaint: self.needs_repaint || other.needs_repaint,
            request_focus: self.request_focus || other.request_focus,
            release_focus: self.release_focus || other.release_focus,
            request_tick: self.request_tick || other.request_tick,
            cursor,
        }
    }
}
