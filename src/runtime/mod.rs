//! Pure-`std` Elm-style reactive application runtime, task executor, timers, and subscriptions.
//!
//! Provides:
//! - [`ReactiveApp`] and [`RuntimeDriver`] (aliased as [`TestDriver`]) for Elm-style `new` ->
//!   `update` -> subscription reconciliation -> task submission loops.
//! - [`Task`] and [`AbortHandle`] for immediate, async, blocking, delayed, batched, mapped, and
//!   cancellable work.
//! - [`Executor`] built on safe [`std::task::Wake`] with an explicit five-state atomic machine.
//! - [`BlockingPool`] for bounded blocking worker offloading and [`TimerThread`] / [`TimerQueue`]
//!   for deadline-ordered timers.
//! - [`Subscription`], [`SubscriptionId`], [`Cancellation`], and [`SubscriptionManager`] for
//!   identity- and fingerprint-based lifecycle reconciliation.
//! - [`RuntimeMailbox`] and [`RuntimeEvent`] with coalesced wakeups and bounded drain budgets.
//! - [`TestScheduler`]: seeded, single-threaded, virtual-time scheduler for deterministic tests
//!   (see [`RuntimeDriver::deterministic_seeded`]).
//! - [`Clock`], [`SystemClock`], and [`FakeClock`] for real-time and deterministic virtual time.

pub mod application;
pub mod clock;
pub mod deterministic;
pub mod driver;
pub mod executor;
mod host;
pub(crate) use host::{hit, touch_target};
pub mod mailbox;
pub mod subscription;
pub mod task;
pub mod timer;
pub mod worker;

#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::Instant;

pub use application::{Application, ApplicationHost, ReactiveApp, RuntimeConfig};
pub use clock::{Clock, FakeClock, SystemClock};
pub use deterministic::{
    Quiescence, SchedulerError, Sleep, TestScheduler, TraceEvent, TraceKind, YieldNow,
    failing_seeds, for_each_seed, seeds, with_scheduler,
};
pub use driver::{RuntimeDriver, TestDriver};
pub use executor::{Executor, TaskHandle};
pub use mailbox::{MailboxSender, RuntimeEvent, RuntimeMailbox};
pub use subscription::{
    Cancellation, CancelledFuture, KeyHandling, ReconcileReport, Subscription,
    SubscriptionDiagnostic, SubscriptionId, SubscriptionManager, SubscriptionSender,
};
pub use task::{AbortHandle, BoxFuture, Task, TaskSender};
pub use timer::{ReadyTimer, TimerId, TimerQueue, TimerThread};
pub use worker::BlockingPool;

// The last owner may be the callback running on this very thread. It will leave
// the loop on return because shutdown already set the stop flag.
fn join_other_thread(handle: std::thread::JoinHandle<()>) {
    if handle.thread().id() != std::thread::current().id() {
        let _ = handle.join();
    }
}
