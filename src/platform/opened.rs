//! Addresses the system hands to this application, such as `acme://note/7`.
//!
//! A program names the schemes it opens where it is installed. On Windows and Linux the system
//! then starts it with the address as an argument, and [`single_instance`](super::single_instance)
//! carries that to the running one. macOS starts a program without arguments. It names its schemes
//! under `CFBundleURLTypes` in its `Info.plist`, and each address arrives here, whether it started
//! the program or found it running.

use super::events::EventSink;
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

/// Addresses kept until someone listens. More than this at a start is no person's click.
const KEPT: usize = 64;
/// Longest address handed on, in bytes. Sign-in answers take a few thousand.
const LONGEST: usize = 64 * 1024;

struct Opened {
    sink: Option<EventSink<String>>,
    waiting: VecDeque<String>,
}

static OPENED: Mutex<Opened> = Mutex::new(Opened {
    sink: None,
    waiting: VecDeque::new(),
});

fn lock() -> MutexGuard<'static, Opened> {
    OPENED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Gives every address the system asks this application to open to `sink`, in place of an earlier
/// one. The address that started the program comes first, however late this is called.
///
/// Any web page can send one, so treat it as untrusted: check it, and only show something for it.
/// One with control characters or more than 64 KiB is no address and never arrives. A person who
/// reads it sees it through [`display_text`](crate::untrusted::display_text).
///
/// To get it as an [`Event::User`](crate::Event::User), post it to the window. A handle keeps it
/// until the window is open:
///
/// ```
/// use rusty_gui::platform::{WindowHandle, opened::on_open_address};
/// use std::sync::Arc;
///
/// const LINK: u64 = 1; // your own number for this news
/// let handle = WindowHandle::new(); // the one of `WindowConfig::with_handle`
/// let window = handle.clone();
/// on_open_address(Arc::new(move |address| {
///     window.post_user_event(LINK, address);
/// }));
/// ```
///
/// Or take it from a channel:
///
/// ```
/// use rusty_gui::platform::{events::channel_sink, opened::on_open_address};
///
/// let (sink, addresses) = channel_sink();
/// on_open_address(sink);
/// assert!(addresses.try_recv().is_err());
/// ```
pub fn on_open_address(sink: EventSink<String>) {
    let waiting = {
        let mut opened = lock();
        opened.sink = Some(sink.clone());
        std::mem::take(&mut opened.waiting)
    };
    for address in waiting {
        sink(address);
    }
}

/// Hands on one address, or keeps it until someone listens.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn deliver(address: String) {
    if address.is_empty() || address.len() > LONGEST || address.contains(char::is_control) {
        return;
    }
    let sink = {
        let mut opened = lock();
        match &opened.sink {
            Some(sink) => sink.clone(),
            None => {
                if opened.waiting.len() == KEPT {
                    opened.waiting.pop_front();
                }
                return opened.waiting.push_back(address);
            }
        }
    };
    sink(address);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::events::channel_sink;

    #[test]
    fn an_address_that_started_the_program_waits_for_the_listener_and_damaged_ones_are_left_out() {
        deliver("acme://first".into());
        deliver("acme://second".into());
        deliver("acme://note/7\r\nrm".into());
        deliver(format!("acme://{}", "a".repeat(LONGEST)));
        let (sink, addresses) = channel_sink();
        on_open_address(sink);
        deliver("acme://third".into());
        let got: Vec<String> = addresses.try_iter().collect();
        assert_eq!(got, ["acme://first", "acme://second", "acme://third"]);
        #[cfg(target_os = "macos")]
        {
            super::super::macos::open_for_test("acme://note/7?text=Hello%20there");
            let got: Vec<String> = addresses.try_iter().collect();
            assert_eq!(got, ["acme://note/7?text=Hello%20there"]);
        }
    }
}
