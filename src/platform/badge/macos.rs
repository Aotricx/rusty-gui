//! The label on the icon in the Dock.
use super::Backend;
use crate::platform::macos::{MacWindowExecutor, cls, msg_id, msg_void_id, nsstring, sel};

pub(super) struct Dock;

impl Backend for Dock {
    fn show(&self, count: usize) {
        // AppKit belongs to the main thread. The queue keeps the order.
        MacWindowExecutor::defer(move |_| {
            // SAFETY: on the main thread. The shared application and its tile live as long as
            // the process. No label takes the badge away.
            unsafe {
                let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
                let tile = msg_id(app, sel("dockTile"));
                let label = if count == 0 {
                    std::ptr::null_mut()
                } else {
                    nsstring(&count.to_string())
                };
                msg_void_id(tile, sel("setBadgeLabel:"), label);
            }
        });
    }
}
