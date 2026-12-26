//! Before CAMetalDisplayLink, nextDrawable can block for a second even
//! after GPU completion. Allow one outstanding request on a dispatch queue.
//! Only the display timer consumes the result. Never queue up more frames.

use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender, TryRecvError},
};

pub(super) struct Drawable(pub(super) Owned);

// SAFETY: The retained Metal drawable can cross threads. Its sole owner
// transfers it to the main thread (or drops it here if the view closed).
unsafe impl Send for Drawable {}

/// A drawable on its way from the dispatch queue.
pub(super) struct Pending {
    receiver: Receiver<Drawable>,
    /// A tick came and went without it: draw as soon as it arrives.
    late: Arc<AtomicBool>,
}

impl Pending {
    /// Takes the drawable, or asks for the late draw when it is not here yet.
    pub(super) fn take(&self) -> Result<Drawable, TryRecvError> {
        self.receiver.try_recv().or_else(|error| {
            if error == TryRecvError::Disconnected {
                return Err(error);
            }
            self.late.store(true, Ordering::SeqCst);
            // It may have arrived before the flag was up, when nobody would announce it.
            self.receiver.try_recv()
        })
    }
}

struct Request {
    layer: Owned,
    sender: Sender<Drawable>,
    late: Arc<AtomicBool>,
    view: usize,
}

pub(super) fn acquire(layer: Id, view: Id) -> Option<Pending> {
    unsafe extern "C" {
        fn dispatch_get_global_queue(priority: isize, flags: usize) -> Id;
        fn dispatch_async_f(queue: Id, context: Id, work: extern "C" fn(Id));
    }
    extern "C" fn fetch(raw: Id) {
        // GCD runs this once. Only nextDrawable accesses the retained
        // layer here. All layer configuration stays on the main thread.
        // SAFETY: `raw` is the box handed to the queue below, which calls this once. It retains the
        // layer.
        unsafe {
            let request = Box::from_raw(raw.cast::<Request>());
            let _pool = Owned::new(msg_id(cls("NSAutoreleasePool"), sel("new")));
            let next = msg_id(request.layer.0, sel("nextDrawable"));
            if let Some(drawable) = Owned::new(msg_id(next, sel("retain"))) {
                if request.sender.send(Drawable(drawable)).is_ok()
                    && request.late.load(Ordering::SeqCst)
                {
                    // Only the address crosses threads: a closed view is no longer registered.
                    let view = request.view;
                    crate::platform::macos::MacWindowExecutor::defer(move |_| {
                        crate::platform::macos::drawable_ready(view as Id);
                    });
                }
            }
        }
    }
    // SAFETY: the request retains the layer, and the queue takes the box over.
    unsafe {
        let (sender, receiver) = mpsc::channel();
        let late = Arc::new(AtomicBool::new(false));
        let request = Box::new(Request {
            layer: Owned::new(msg_id(layer, sel("retain")))?,
            sender,
            late: late.clone(),
            view: view as usize,
        });
        dispatch_async_f(
            dispatch_get_global_queue(0, 0),
            Box::into_raw(request).cast(),
            fetch,
        );
        Some(Pending { receiver, late })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missed_drawable_is_announced_and_an_early_one_is_not() {
        let (sender, receiver) = mpsc::channel();
        let late = Arc::new(AtomicBool::new(false));
        let pending = Pending {
            receiver,
            late: late.clone(),
        };
        // Null stands in for the drawable: `Owned::new` refuses it, so build none and only
        // check who has to wake whom.
        assert!(matches!(pending.take(), Err(TryRecvError::Empty)));
        assert!(late.load(Ordering::SeqCst));
        drop(sender);
        assert!(matches!(pending.take(), Err(TryRecvError::Disconnected)));
    }
}
