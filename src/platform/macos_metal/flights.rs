//! Nonblocking counting semaphore. Each permit names the only mutable atlas
//! and upload slot it protects. Only the main thread takes permits, Metal's
//! completion threads return them, possibly out of order and after teardown.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) const COUNT: usize = 3;

#[derive(Default)]
pub(super) struct Flights {
    busy: [AtomicBool; COUNT],
    failed: AtomicBool,
}

impl Flights {
    pub(super) fn available(&self) -> Option<usize> {
        self.busy.iter().position(|b| !b.load(Ordering::Acquire))
    }

    /// The GPU has finished every frame.
    pub(super) fn landed(&self) -> bool {
        self.busy.iter().all(|b| !b.load(Ordering::Acquire))
    }

    pub(super) fn take_error(&self) -> bool {
        self.failed.swap(false, Ordering::AcqRel)
    }

    pub(super) fn submit(&self, slot: usize) {
        self.busy[slot].store(true, Ordering::Release);
    }

    pub(super) fn complete(&self, slot: usize, failed: bool) {
        if failed {
            self.failed.store(true, Ordering::Release);
        }
        self.busy[slot].store(false, Ordering::Release);
    }

    // Register only after all fallible encoding has succeeded. Metal copies
    // the stack block, then invokes it once for the committed buffer.
    pub(super) fn track(self: &Arc<Self>, command: Id, slot: usize) {
        self.submit(slot);
        let block = Completion {
            isa: ptr::addr_of!(_NSConcreteStackBlock).cast(),
            flags: 0,
            reserved: 0,
            invoke: completed,
            descriptor: &DESCRIPTOR,
            flights: Arc::into_raw(self.clone()),
            slot,
        };
        // SAFETY: a live command buffer, which copies the block and with it the one strong
        // reference that `completed` takes back.
        unsafe {
            send!(command,"addCompletedHandler:",(),*const Completion => &block);
        }
    }
}

unsafe extern "C" {
    static _NSConcreteStackBlock: [*const c_void; 0];
}

#[repr(C)]
struct Descriptor {
    reserved: usize,
    size: usize,
}

static DESCRIPTOR: Descriptor = Descriptor {
    reserved: 0,
    size: size_of::<Completion>(),
};

#[repr(C)]
struct Completion {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*const Completion, Id),
    descriptor: *const Descriptor,
    flights: *const Flights,
    slot: usize,
}

unsafe extern "C" fn completed(block: *const Completion, command: Id) {
    // The copied block owns a single strong reference, never the renderer
    // or the view. Don't call AppKit from the GPU completion thread.
    // SAFETY: Metal keeps the copied block alive while its handler runs, and runs it once, so its
    // one strong reference is taken back once.
    unsafe {
        let flights = Arc::from_raw((*block).flights);
        flights.complete((*block).slot, send!(command, "status", usize) != 4);
        if super::super::frame_stats::level() > 0 {
            let start = send!(command, "GPUStartTime", f64);
            let end = send!(command, "GPUEndTime", f64);
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr(),
                "metal_completed gpu_us={:.0}",
                (end - start) * 1e6
            );
        }
    }
}
