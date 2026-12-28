//! Cross-thread wake, redraw and user-event delivery.
//!
//! A [`WindowHandle`] is a cheap, cloneable, `Send + Sync` reference to one window's event
//! loop. Any thread can call [`WindowHandle::wake`] to rouse the native loop, request a
//! redraw and have an [`Event::Wake`] delivered on the UI thread, or
//! [`WindowHandle::post_event`] to deliver an arbitrary event (user events, async dialog
//! results) in order. Wakes coalesce: a burst of calls produces a single loop wake-up and one
//! [`Event::Wake`], so idle windows still consume zero frames.
//!
//! Backends [`bind`](WindowHandle::bind) a platform notifier when the window opens and
//! [`close`](WindowHandle::close) the handle when it goes away. Work posted before a window
//! binds the handle is queued and flushed at bind time.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use super::chrome::{WindowChrome, WindowControl, WindowUpdates};
use crate::event::{Event, UserEvent};
use crate::{Color, Pixmap, Point};

/// Most events a window keeps queued while its UI thread is busy.
const MAX_QUEUED_EVENTS: usize = 65_536;
/// Most [`Event::User`] payload bytes a window keeps queued.
const MAX_QUEUED_BYTES: usize = 64 * 1024 * 1024;

/// A thread-safe callback that wakes a window's event loop.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State {
    queue: VecDeque<Event>,
    /// [`Event::User`] payload bytes in `queue`.
    queued_bytes: usize,
    redraw: bool,
    wake_event: bool,
    notified: bool,
    notify: Option<Waker>,
    closed: bool,
    /// Latest title / chrome ever requested (readable at any time).
    title: Option<String>,
    chrome: Option<WindowChrome>,
    /// Title / chrome / control requests not yet applied by the backend.
    pending: WindowUpdates,
    capture: bool,
    frame: Option<Arc<Pixmap>>,
    maximized: bool,
    #[cfg(target_os = "linux")]
    passive_start: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    requests: AtomicU64,
}

/// The windows of native backends.
static NATIVE: Registry = Registry(Mutex::new(Vec::new()));

struct Registry(Mutex<Vec<Weak<Shared>>>);

impl Registry {
    fn add(&self, handle: &WindowHandle) {
        let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
        list.retain(|w| w.strong_count() > 0);
        list.push(Arc::downgrade(&handle.shared));
    }

    /// Collected first: a notifier must not run under the list lock.
    fn open(&self) -> Vec<WindowHandle> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(|w| {
                Some(WindowHandle {
                    shared: w.upgrade()?,
                })
            })
            .collect()
    }

    fn request_redraw(&self) {
        for handle in self.open() {
            handle.request_redraw();
        }
    }
}

/// Gives every open native window an [`Event::Wake`] and a repaint.
pub(crate) fn wake_native_windows() {
    for handle in NATIVE.open() {
        handle.wake();
    }
}

/// Repaints every open native window.
pub(crate) fn redraw_native_windows() {
    NATIVE.request_redraw();
}

/// Cloneable, `Send + Sync` handle used to wake a window from any thread.
#[derive(Clone, Default)]
pub struct WindowHandle {
    shared: Arc<Shared>,
}

impl fmt::Debug for WindowHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowHandle")
            .field("wake_count", &self.wake_count())
            .field("open", &self.is_open())
            .finish()
    }
}

impl WindowHandle {
    /// Creates an unbound handle. Requests queue until a window binds it.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A poisoned lock only means another thread panicked mid-update of plain data.
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Returns the notifier to run (outside the lock) when the loop needs waking.
    fn arm(state: &mut State) -> Option<Waker> {
        if state.notified {
            return None;
        }
        let notify = state.notify.clone()?;
        state.notified = true;
        Some(notify)
    }

    fn request(&self, edit: impl FnOnce(&mut State)) -> bool {
        let notify = {
            let mut state = self.lock();
            if state.closed {
                return false;
            }
            self.shared.requests.fetch_add(1, Ordering::Relaxed);
            edit(&mut state);
            Self::arm(&mut state)
        };
        if let Some(notify) = notify {
            notify();
        }
        true
    }

    /// Wakes the event loop, requests a redraw and delivers one [`Event::Wake`].
    /// Returns `false` when the window has closed.
    pub fn wake(&self) -> bool {
        self.request(|s| {
            s.redraw = true;
            s.wake_event = true;
        })
    }

    /// Wakes the event loop and repaints without delivering an event.
    pub fn request_redraw(&self) -> bool {
        self.request(|s| s.redraw = true)
    }

    /// Queues `event` for in-order delivery on the UI thread and wakes the loop. The window
    /// repaints only if the widget that handles the event asks for it.
    ///
    /// Returns `false`, dropping the event, when the window has closed or the UI thread is so
    /// far behind that the queue is full.
    pub fn post_event(&self, event: Event) -> bool {
        let bytes = match &event {
            Event::User(user) => user.data.len(),
            _ => 0,
        };
        let mut queued = false;
        let open = self.request(|s| {
            if s.queue.len() < MAX_QUEUED_EVENTS
                && (bytes == 0 || s.queued_bytes.saturating_add(bytes) <= MAX_QUEUED_BYTES)
            {
                s.queued_bytes = s.queued_bytes.saturating_add(bytes);
                s.queue.push_back(event);
                queued = true;
            }
        });
        open && queued
    }

    /// Records that the last notification never reached the native loop (a full message
    /// queue), so that the next request notifies again.
    #[cfg_attr(not(any(test, windows)), allow(dead_code))]
    pub(crate) fn notify_failed(&self) {
        self.lock().notified = false;
    }

    /// Delivers [`Event::User`] with `tag` and `data` on the UI thread.
    pub fn post_user_event(&self, tag: u64, data: impl Into<String>) -> bool {
        self.post_event(Event::User(UserEvent {
            tag,
            data: data.into(),
        }))
    }

    /// A plain `Arc<dyn Fn() + Send + Sync>` that calls [`Self::wake`], for APIs that
    /// accept a generic waker (for example `ApplicationHost::set_wake_hook`).
    #[must_use]
    pub fn waker(&self) -> Waker {
        let handle = self.clone();
        Arc::new(move || {
            handle.wake();
        })
    }

    /// Sets the native window title. Applied on the UI thread; the latest value wins.
    /// NUL characters are dropped. Returns `false` when the window has closed.
    pub fn set_title(&self, title: impl Into<String>) -> bool {
        let title = title.into().replace('\0', "");
        self.request(|s| {
            s.redraw = true;
            s.title = Some(title.clone());
            s.pending.title = Some(title);
        })
    }

    /// Replaces the window chrome (title bar height, controls side and style, colour, title
    /// visibility). Applied on the UI thread; the latest value wins. Returns `false` when the
    /// window has closed.
    pub fn set_chrome(&self, chrome: WindowChrome) -> bool {
        self.request(|s| {
            s.redraw = true;
            s.chrome = Some(chrome);
            s.pending.chrome = Some(chrome);
        })
    }

    /// Asks the window to close, minimize or toggle maximize, as a custom title bar's
    /// buttons do. Requests are applied in order. Returns `false` when the window has closed.
    pub fn request_control(&self, control: WindowControl) -> bool {
        self.request(|s| {
            s.redraw = true;
            s.pending.controls.push(control);
        })
    }

    /// The most recent title set through [`Self::set_title`], if any.
    #[must_use]
    pub fn title(&self) -> Option<String> {
        self.lock().title.clone()
    }

    /// The most recent chrome set through [`Self::set_chrome`], if any.
    #[must_use]
    pub fn chrome(&self) -> Option<WindowChrome> {
        self.lock().chrome
    }

    /// Takes the title, chrome and control requests pending since the last call. Backends
    /// call this on the UI thread after [`Self::drain`] and apply the result natively.
    pub fn take_updates(&self) -> WindowUpdates {
        std::mem::take(&mut self.lock().pending)
    }

    /// Ask the Linux desktop to leave the keyboard in the current application when
    /// opening this window, for example after an automatic update. Call before opening.
    /// The window manager decides whether to honor the request.
    #[cfg(target_os = "linux")]
    pub fn open_without_focus(&self) {
        self.lock().passive_start = true;
    }

    #[cfg(target_os = "linux")]
    pub(in crate::platform) fn take_passive_start(&self) -> bool {
        std::mem::take(&mut self.lock().passive_start)
    }

    /// Whether the window was asked to be maximized before it opened. A backend that can open it
    /// that way takes the request here, so that nothing turns it around afterwards.
    #[cfg(target_os = "linux")]
    pub(in crate::platform) fn take_opens_maximized(&self) -> bool {
        let controls = &mut self.lock().pending.controls;
        let before = controls.len();
        controls.retain(|control| *control != WindowControl::ToggleMaximize);
        (before - controls.len()) % 2 == 1
    }

    /// Turns frame capture on or off. While on, the backend keeps a copy of each presented
    /// frame for [`Self::last_frame`] (an eyedropper, screenshots). Enabling also requests a
    /// redraw so the first frame arrives promptly; disabling drops the retained frame.
    /// Capture is off by default because copying a frame costs memory bandwidth.
    pub fn set_frame_capture(&self, on: bool) -> bool {
        self.request(|s| {
            s.capture = on;
            if on {
                s.redraw = true;
            } else {
                s.frame = None;
            }
        })
    }

    /// Whether frame capture is on.
    #[must_use]
    pub fn frame_capture(&self) -> bool {
        self.lock().capture
    }

    /// A snapshot of the last presented frame in physical pixels, or `None` when capture is
    /// off or no frame has been presented since it was enabled.
    #[must_use]
    pub fn last_frame(&self) -> Option<Pixmap> {
        self.last_frame_shared().map(|frame| (*frame).clone())
    }

    /// Like [`Self::last_frame`] without copying the pixels.
    #[must_use]
    pub fn last_frame_shared(&self) -> Option<Arc<Pixmap>> {
        self.lock().frame.clone()
    }

    /// Reads the colour at logical window coordinate `pos` from the last presented frame.
    /// `None` when there is no frame or `pos` is outside it.
    #[must_use]
    pub fn read_pixel(&self, pos: Point) -> Option<Color> {
        self.last_frame_shared()?.read_logical(pos)
    }

    /// Called by backends after presenting a frame. Copies the pixels only when capture is on.
    pub fn publish_frame(&self, frame: &Pixmap) {
        let mut state = self.lock();
        if state.capture && !state.closed {
            state.frame = Some(Arc::new(frame.clone()));
        }
    }

    /// Total accepted wake, redraw and post requests since creation.
    #[must_use]
    pub fn wake_count(&self) -> u64 {
        self.shared.requests.load(Ordering::Relaxed)
    }

    /// Whether the system shows the window maximized, so its size is not the one it goes back to.
    /// Known before the layout in the new size on Windows and soon after it on Linux. Elsewhere this
    /// is `false`.
    #[must_use]
    pub fn is_maximized(&self) -> bool {
        self.lock().maximized
    }

    /// Called by backends when the system shows the window maximized or back at its size.
    pub fn set_maximized(&self, maximized: bool) {
        self.lock().maximized = maximized;
    }

    /// Whether requests are still accepted (the window has not closed).
    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.lock().closed
    }

    /// Binds the platform notifier that rouses the native loop. Queued work is flushed by
    /// calling it once immediately. Called by backends when a window opens.
    pub fn bind(&self, notify: Waker) {
        let flush = {
            let mut state = self.lock();
            if state.closed {
                return;
            }
            state.notify = Some(Arc::clone(&notify));
            state.notified = false;
            let pending = state.redraw || state.wake_event || !state.queue.is_empty();
            if pending {
                state.notified = true;
            }
            pending
        };
        if flush {
            notify();
        }
    }

    /// [`Self::bind`] for a native window, called on its UI thread. The window is
    /// repainted when work that thread did not wait for (a fallback font) is ready.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub(crate) fn bind_native(&self, notify: Waker) {
        crate::font_fallback::mark_native_thread();
        NATIVE.add(self);
        self.bind(notify);
    }

    /// [`Self::bind`] for a surface inside an app or a page of its own.
    pub(crate) fn bind_hosted(&self, notify: Waker) {
        NATIVE.add(self);
        self.bind(notify);
    }

    /// Stops accepting requests and drops queued work. Called by backends on window close.
    pub fn close(&self) {
        let mut state = self.lock();
        state.closed = true;
        state.notify = None;
        state.queue.clear();
        state.queued_bytes = 0;
        state.redraw = false;
        state.wake_event = false;
    }

    /// Drains pending work on the UI thread, calling `dispatch` for each event in order
    /// (queued events first, then one coalesced [`Event::Wake`]). Returns `None` when
    /// nothing was pending, otherwise whether a redraw was requested.
    pub fn drain(&self, mut dispatch: impl FnMut(&Event)) -> Option<bool> {
        let (events, redraw, wake) = {
            let mut state = self.lock();
            state.notified = false;
            let events: Vec<Event> = state.queue.drain(..).collect();
            state.queued_bytes = 0;
            let redraw = std::mem::take(&mut state.redraw);
            let wake = std::mem::take(&mut state.wake_event);
            (events, redraw, wake)
        };
        if events.is_empty() && !redraw && !wake {
            return None;
        }
        for event in &events {
            dispatch(event);
        }
        if wake {
            dispatch(&Event::Wake);
        }
        Some(redraw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn registered_windows_are_redrawn_until_closed() {
        let registry = Registry(Mutex::new(Vec::new()));
        let handle = WindowHandle::new();
        let wakes = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&wakes);
        handle.bind(Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        registry.add(&handle);
        registry.request_redraw();
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        assert_eq!(handle.drain(|_| {}), Some(true));
        handle.close();
        registry.request_redraw();
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_failed_notification_is_retried_by_the_next_request() {
        let handle = WindowHandle::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        handle.bind(Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        handle.wake();
        handle.notify_failed();
        handle.wake();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn posted_events_do_not_force_a_repaint() {
        let handle = WindowHandle::new();
        assert!(handle.post_user_event(1, "x"));
        assert_eq!(handle.drain(|_| {}), Some(false));
    }

    #[test]
    fn the_event_queue_is_bounded_and_drains_back_to_empty() {
        let handle = WindowHandle::new();
        for _ in 0..MAX_QUEUED_EVENTS {
            assert!(handle.post_event(Event::Wake));
        }
        assert!(!handle.post_event(Event::Wake), "full queue");
        let big = "x".repeat(MAX_QUEUED_BYTES / 2 + 1);
        handle.drain(|_| {});
        assert!(handle.post_user_event(1, big.clone()));
        assert!(!handle.post_user_event(1, big.clone()), "too many bytes");
        handle.drain(|_| {});
        assert!(handle.post_user_event(1, big));
    }
}
