//! Input events (pointer, keyboard, text, focus, window resize) and event responses.

use std::ops::Range;
use std::path::PathBuf;

use crate::geometry::{Point, Size};
use crate::input::{CursorIcon, Keystroke};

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

/// Whether `m` asks for a shortcut: Control or Command is held. A keystroke that `AltGr`
/// used to type a character never gets here: only Windows reports `AltGr` as Control+Alt,
/// and its backend commits such a keystroke as text alone.
pub(crate) const fn is_shortcut(m: Modifiers) -> bool {
    m.ctrl || m.meta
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
    /// A printable character key (used for shortcuts like Cmd+A / Cmd+C), or a function key:
    /// see [`Key::function`].
    Character(char),
    /// Any other unmapped key.
    Unknown,
}

impl Key {
    /// The Insert key (Help on older Apple keyboards).
    pub const INSERT: Self = Self::Character('\u{f727}');
    /// The key that opens the context menu, next to the right Control key.
    pub const MENU: Self = Self::Character('\u{f735}');

    /// Function key `F1` to `F24`. Every platform layer reports these, like [`Self::INSERT`] and
    /// [`Self::MENU`], as the private-use character macOS gives them.
    #[must_use]
    pub const fn function(number: u8) -> Self {
        if number == 0 || number > 24 {
            return Self::Unknown;
        }
        match char::from_u32(0xf703 + number as u32) {
            Some(c) => Self::Character(c),
            None => Self::Unknown,
        }
    }

    /// The number of a function key: 5 for `F5`.
    #[must_use]
    pub const fn function_number(self) -> Option<u8> {
        match self {
            Self::Character(c) if c as u32 >= 0xf704 && c as u32 <= 0xf71b => {
                Some((c as u32 - 0xf703) as u8)
            }
            _ => None,
        }
    }

    /// Whether this press opens the context menu of what has focus: the menu key, or `Shift+F10`.
    #[must_use]
    pub const fn opens_context_menu(self, modifiers: Modifiers) -> bool {
        let shift_only = !modifiers.ctrl && !modifiers.alt && !modifiers.meta;
        match self {
            Self::Character('\u{f735}') => shift_only,
            Self::Character('\u{f70d}') => shift_only && modifiers.shift,
            _ => false,
        }
    }
}

/// Lifecycle phase of one touch contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    /// A finger touched the surface.
    Started,
    /// A finger already in contact moved.
    Moved,
    /// A finger lifted normally.
    Ended,
    /// The system cancelled the contact (palm rejection, focus loss, gesture takeover).
    Cancelled,
}

/// Phase of a trackpad / touch scroll gesture as reported by the platform, including the
/// inertial ("momentum") tail the OS keeps sending after the fingers lift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollPhase {
    /// Fingers started scrolling.
    Began,
    /// Fingers lifted; no momentum follows.
    Ended,
    /// The gesture was cancelled.
    Cancelled,
    /// Fingers lifted and the OS starts sending inertial deltas.
    MomentumBegan,
    /// The inertial tail finished.
    MomentumEnded,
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
    /// Encoded PNG from an image drag without a file path.
    Png(Vec<u8>),
    /// One or more filesystem paths dropped from the OS.
    Files(Vec<PathBuf>),
    /// Files dropped on a browser page, which have no paths.
    /// [`Self::into_files`] takes the files of any system.
    Picked(Vec<crate::files::PickedFile>),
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
    /// scroll and its phases, pinch, turn, side buttons, held finger, multi-click, context menu and file drop),
    /// or `None` for the rest.
    #[must_use]
    pub fn pointer_position(&self) -> Option<Point> {
        match *self {
            Self::PointerMove(pos)
            | Self::PointerDown { pos, .. }
            | Self::PointerUp { pos, .. }
            | Self::Scroll { pos, .. }
            | Self::ScrollPhase { pos, .. }
            | Self::Magnify { pos, .. }
            | Self::Rotate { pos, .. }
            | Self::SmartMagnify { pos }
            | Self::Navigate { pos, .. }
            | Self::LongPress { pos }
            | Self::MultiClick { pos, .. }
            | Self::ContextMenu { pos }
            | Self::FileDrop { pos, .. } => Some(pos),
            _ => None,
        }
    }

    /// Whether this is the press of `keys`, such as `"secondary-f"` or `"delete"`.
    ///
    /// `secondary` is Command on a Mac and Ctrl elsewhere, so `"secondary-shift-z"` is the usual
    /// key to redo on every system. The names of all keys are in [`Keystroke`]. Ask it in
    /// [`WindowRoot::on_event`](crate::WindowRoot::on_event), for keys without Ctrl or Command
    /// after [`was_taken`](crate::WindowRoot::was_taken), as a text field uses those itself.
    ///
    /// ```
    /// use rusty_gui::{Event, Key, Modifiers};
    ///
    /// let modifiers = Modifiers::default();
    /// let press = Event::KeyDown { key: Key::Escape, modifiers, keypad: false };
    /// assert!(press.is_key("escape") && !press.is_key("shift-escape"));
    /// ```
    ///
    /// # Panics
    /// In a debug build when `keys` names no key, as a shortcut that never works is hard to notice.
    #[must_use]
    pub fn is_key(&self, keys: &str) -> bool {
        let Self::KeyDown {
            key, mut modifiers, ..
        } = *self
        else {
            return false;
        };
        // A browser on a Mac reports Command as Control and Meta.
        if cfg!(target_arch = "wasm32") && modifiers.ctrl {
            modifiers.meta = false;
        }
        let wanted = Keystroke::parse(keys);
        debug_assert!(wanted.is_ok(), "{keys:?} is no key: {wanted:?}");
        wanted.is_ok_and(|wanted| wanted == Keystroke::new(key, modifiers))
    }
}

/// Platform-neutral UI event dispatched into the widget tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Pointer moved to `pos` in logical window coordinates.
    ///
    /// A pointer that leaves the window is reported as a move to `(-1, -1)`, so what follows the
    /// pointer ends there. While a button is held the drag goes on with positions outside of the
    /// window, and the leaving is reported after the release.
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
        /// Horizontal viewport delta (positive reveals content to the right).
        delta_x: f32,
        /// Vertical scroll delta (positive scrolls down).
        delta_y: f32,
        /// Active modifiers.
        modifiers: Modifiers,
    },
    /// Edge of a platform scroll gesture; sent around the matching [`Event::Scroll`] deltas
    /// (`Began` before the first delta, `Ended`/`MomentumEnded` after the last). Lets widgets
    /// suppress snapping or animations while fingers or inertia drive the content.
    ScrollPhase {
        /// Logical pointer position.
        pos: Point,
        /// Which edge of the gesture this is.
        phase: ScrollPhase,
    },
    /// Raw touch contact in logical window coordinates. Every window offers it to its widgets
    /// first. When none takes it, the window turns what the finger does into clicks, multi-clicks,
    /// scrolls, long presses, magnify and rotate events, and an
    /// [`ApplicationHost`](crate::runtime::ApplicationHost) without a window does the same.
    Touch {
        /// Stable identifier of the contact for its lifetime.
        id: u64,
        /// Contact phase.
        phase: TouchPhase,
        /// Logical contact position.
        pos: Point,
    },
    /// Pinch / trackpad magnification. `delta` is the relative scale change since the previous
    /// event (`0.05` = 5 % larger, negative shrinks), centred on `pos`.
    Magnify {
        /// Gesture centre.
        pos: Point,
        /// Relative scale change.
        delta: f32,
    },
    /// Two-finger rotation. `delta` is in radians since the previous event, positive clockwise
    /// on screen, centred on `pos`.
    Rotate {
        /// Gesture centre.
        pos: Point,
        /// Rotation in radians (clockwise positive).
        delta: f32,
    },
    /// Trackpad "smart zoom" (two-finger double tap) at `pos`.
    SmartMagnify {
        /// Gesture position.
        pos: Point,
    },
    /// A touch was held in place long enough to count as a long press. Widgets that handle it
    /// return `handled`; unclaimed long presses become [`Event::ContextMenu`] at `pos`.
    LongPress {
        /// Logical position of the held contact.
        pos: Point,
    },
    /// The Back or Forward button on the side of a mouse was clicked over `pos`. It arrives when
    /// the button is released, on macOS, Windows and Linux, and never as a middle click. What is
    /// under the pointer goes there, such as a page with a history of its own, else the window. In a
    /// browser the browser itself goes back, see `docs/PORTABLE.md`.
    Navigate {
        /// Logical pointer position.
        pos: Point,
        /// Forward instead of back.
        forward: bool,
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
    /// The screens of the computer changed, or their scale, or the panels on them. Windows that
    /// keep a place of their own look for it again, also behind others. Linux and Windows say so, on
    /// macOS the window manager sees to it.
    ScreensChanged,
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

impl Event {
    /// The pointer left the window, or the finger that held something let go of it.
    pub(crate) fn is_leave(&self) -> bool {
        matches!(self, Self::PointerMove(p) if p.x == -1. && p.y == -1.)
    }
    /// Whoever takes this also gets the moves and the release that follow. A finger that holds
    /// something carries it on without another press.
    pub(crate) fn begins_hold(&self) -> bool {
        matches!(self, Self::PointerDown { .. } | Self::LongPress { .. })
    }
}

impl EventResponse {
    /// Consume input in a popup while leaving unclaimed text keys for the native IME.
    /// Return directly to the host so the event cannot reach a lower layer.
    pub(crate) fn in_popup(mut self, event: &Event) -> Self {
        self.handled |= !matches!(
            event,
            Event::KeyDown {
                key: Key::Character(_) | Key::Unknown, modifiers, ..
            } if !modifiers.meta && !modifiers.ctrl
        );
        self
    }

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

#[cfg(test)]
mod shortcut_tests {
    use super::*;

    #[test]
    fn control_or_command_asks_for_a_shortcut() {
        let none = Modifiers::default();
        let ctrl = Modifiers { ctrl: true, ..none };
        assert!(!is_shortcut(none));
        assert!(is_shortcut(ctrl));
        assert!(is_shortcut(Modifiers { meta: true, ..none }));
        assert!(is_shortcut(Modifiers { alt: true, ..ctrl }));
    }
}
