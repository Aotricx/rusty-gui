//! Before CAMetalDisplayLink, nextDrawable can block for a second even
//! after GPU completion. Allow one outstanding request on a dispatch queue.
//! Only the display timer consumes the result. Never queue up more frames.

use super::*;
use std::sync::mpsc::{self, Receiver, Sender};

pub(super) struct Drawable(pub(super) Owned);

// SAFETY: The retained Metal drawable can cross threads. Its sole owner
// transfers it to the main thread (or drops it here if the view closed).
unsafe impl Send for Drawable {}

struct Request {
    layer: Owned,
    sender: Sender<Drawable>,
}

pub(super) fn acquire(layer: Id) -> Option<Receiver<Drawable>> {
    unsafe extern "C" {
        fn dispatch_get_global_queue(priority: isize, flags: usize) -> Id;
        fn dispatch_async_f(queue: Id, context: Id, work: extern "C" fn(Id));
    }
    extern "C" fn fetch(raw: Id) {
        // GCD runs this once. Only nextDrawable accesses the retained
        // layer here. All layer configuration stays on the main thread.
        unsafe {
            let request = Box::from_raw(raw.cast::<Request>());
            let _pool = Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new")));
            let next = msg_id(request.layer.0, sel("nextDrawable"));
            if let Some(drawable) = Owned::new(msg_id(next, sel("retain"))) {
                let _ = request.sender.send(Drawable(drawable));
            }
        }
    }
    unsafe {
        let (sender, receiver) = mpsc::channel();
        let request = Box::new(Request {
            layer: Owned::new(msg_id(layer, sel("retain")))?,
            sender,
        });
        dispatch_async_f(
            dispatch_get_global_queue(0, 0),
            Box::into_raw(request).cast(),
            fetch,
        );
        Some(receiver)
    }
}
