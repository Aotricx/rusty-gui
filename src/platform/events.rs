//! Delivering desktop-service callbacks (tray clicks, notification clicks, second launches)
//! to an application.
//!
//! Every service takes an [`EventSink`]: a thread-safe function it calls from its own
//! background thread. Build one that
//!
//! * posts to a window with [`window_sink`], so the widget tree receives an
//!   [`Event::User`] on the UI thread (decode it with [`ServiceEvent::from_event`]), or
//! * feeds an `mpsc` channel with [`channel_sink`], or
//! * is any closure you write yourself.
//!
//! Sinks run on service threads: keep them quick and never block in them.

use super::WindowHandle;
use crate::event::Event;
use crate::ipc::json::JsonValue;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

/// A thread-safe callback receiving service events of type `T`.
pub type EventSink<T> = Arc<dyn Fn(T) + Send + Sync>;

/// An event that can travel through [`Event::User`].
pub trait ServiceEvent: Sized {
    /// The [`UserEvent::tag`](crate::UserEvent::tag) this event type uses.
    const TAG: u64;
    /// Serialises the event to the `data` string.
    fn encode(&self) -> String;
    /// Parses the `data` string back.
    fn decode(data: &str) -> Option<Self>;

    /// Decodes `event` when it is a user event of this type.
    fn from_event(event: &Event) -> Option<Self> {
        match event {
            Event::User(u) if u.tag == Self::TAG => Self::decode(&u.data),
            _ => None,
        }
    }
}

/// A sink that posts each event to `handle`'s window as an [`Event::User`]. Events sent
/// after the window closed are dropped.
pub fn window_sink<T: ServiceEvent + 'static>(handle: &WindowHandle) -> EventSink<T> {
    let handle = handle.clone();
    Arc::new(move |event: T| {
        handle.post_user_event(T::TAG, event.encode());
    })
}

/// A sink and the receiver of the events it is given.
#[must_use]
pub fn channel_sink<T: Send + 'static>() -> (EventSink<T>, Receiver<T>) {
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    (
        Arc::new(move |event: T| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(event);
            }
        }),
        rx,
    )
}

pub(crate) fn json_string(value: &JsonValue) -> String {
    crate::ipc::json::to_json_string(value)
}

pub(crate) fn json_parse(data: &str) -> Option<JsonValue> {
    crate::ipc::json::parse_json(data).ok()
}
