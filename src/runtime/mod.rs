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
//! - [`Clock`], [`SystemClock`], and [`FakeClock`] for real-time and deterministic virtual time.

pub mod application;
pub mod clock;
pub mod driver;
pub mod executor;
mod host;
pub mod mailbox;
pub mod subscription;
pub mod task;
pub mod timer;
pub mod worker;

pub use application::{Application, ApplicationHost, ReactiveApp, RuntimeConfig};
pub use clock::{Clock, FakeClock, SystemClock};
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
