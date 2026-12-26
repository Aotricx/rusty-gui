//! Pointer metadata: a millisecond timestamp and the kind of device (mouse, touch, pen).
//!
//! The pointer [`Event`] variants keep their original shape so existing code compiles
//! unchanged. Hosts publish the metadata of the pointer event being dispatched for the
//! duration of that `handle_event` call; read it with [`Event::pointer_info`] (or
//! [`pointer_info`]). Apps use it to compute swipe velocity from successive timestamps and to
//! ignore mouse input for swipe gestures.

use crate::runtime::Instant;
use std::cell::Cell;
use std::sync::OnceLock;

use crate::event::Event;

/// Device that produced a pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum PointerKind {
    /// Mouse, trackpad or any indirect pointing device.
    #[default]
    Mouse,
    /// Finger on a touch screen.
    Touch,
    /// Stylus.
    Pen,
}

impl PointerKind {
    /// `true` for a mouse or trackpad.
    #[must_use]
    pub const fn is_mouse(self) -> bool {
        matches!(self, Self::Mouse)
    }

    /// `true` for devices that touch the surface directly (touch and pen).
    #[must_use]
    pub const fn is_direct(self) -> bool {
        !self.is_mouse()
    }
}

/// How far a finger or a mouse may stray before a press becomes a drag. A finger strays further.
pub(crate) const fn finger_slop(roomy: bool) -> f32 {
    if roomy { 16. } else { 10. }
}

/// Timestamp and device kind of a pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerInfo {
    /// Event time in milliseconds on a monotonic, platform-defined base. Only differences
    /// between timestamps are meaningful.
    pub time_ms: u64,
    /// Device that produced the event.
    pub kind: PointerKind,
}

impl PointerInfo {
    /// Creates metadata with an explicit timestamp.
    #[must_use]
    pub const fn new(time_ms: u64, kind: PointerKind) -> Self {
        Self { time_ms, kind }
    }

    /// Mouse metadata stamped with the current monotonic time.
    #[must_use]
    pub fn now() -> Self {
        Self::new(monotonic_ms(), PointerKind::Mouse)
    }
}

impl Default for PointerInfo {
    fn default() -> Self {
        Self::now()
    }
}

/// Milliseconds since the first call in this process (monotonic).
fn monotonic_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

thread_local! {
    static CURRENT: Cell<Option<PointerInfo>> = const { Cell::new(None) };
}

/// Metadata of the pointer event currently being dispatched on this thread. Outside a
/// dispatch it describes "now" as a mouse event.
#[must_use]
pub fn pointer_info() -> PointerInfo {
    CURRENT.get().unwrap_or_default()
}

/// Runs `body` with `info` published as the current pointer metadata, restoring the previous
/// value afterwards (also on unwind). Hosts wrap event dispatch in this; tests can use it to
/// drive widgets directly.
pub fn with_pointer_info<R>(info: PointerInfo, body: impl FnOnce() -> R) -> R {
    struct Restore(Option<PointerInfo>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _restore = Restore(CURRENT.replace(Some(info)));
    body()
}

impl Event {
    /// Whether this event is addressed to a pointer position (move, press, release, multi-click,
    /// scroll, context menu or file drop).
    #[must_use]
    pub fn is_pointer(&self) -> bool {
        self.pointer_position().is_some()
    }

    /// Timestamp and device kind for pointer events; `None` for everything else. Valid while the
    /// event is being dispatched (inside `handle_event`).
    #[must_use]
    pub fn pointer_info(&self) -> Option<PointerInfo> {
        self.is_pointer().then(pointer_info)
    }
}
