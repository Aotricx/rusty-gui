//! Thread-safe runtime mailbox with coalesced host wakeups and bounded drain budgets.

use crate::runtime::Instant;
use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Events delivered from background tasks, timers, subscriptions, and UI loops into the runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeEvent<M> {
    /// An application message to dispatch into `ReactiveApp::update`.
    Message(M),
    /// A coalesced wake notification signalling the host loop to poll/drain.
    Wake,
    /// A request for the runtime loop to terminate cleanly.
    ExitRequested,
}

type WakeHook = Arc<dyn Fn() + Send + Sync>;

struct MailboxInner<M> {
    queue: Mutex<VecDeque<RuntimeEvent<M>>>,
    available: Condvar,
    /// Tracks whether a `RuntimeEvent::Wake` entry is already present in `queue`.
    wake_queued: AtomicBool,
    /// Tracks whether the external host wake hook has already been triggered since the last drain.
    host_wake_pending: AtomicBool,
    wake_hook: Mutex<Option<WakeHook>>,
}

/// Thread-safe event mailbox owned by the runtime loop.
///
/// Multiple background producers can push messages or wakeups concurrently via [`MailboxSender`].
/// Wakeups are coalesced via an atomic flag so bursty worker completions never flood the queue or
/// native event loop, and draining supports explicit event-count and time budgets so background
/// traffic cannot starve interactive input.
pub struct RuntimeMailbox<M> {
    inner: Arc<MailboxInner<M>>,
}

impl<M> Default for RuntimeMailbox<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M> fmt::Debug for RuntimeMailbox<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuntimeMailbox")
            .field("len", &self.len())
            .field("wake_pending", &self.is_wake_pending())
            .finish()
    }
}

impl<M> RuntimeMailbox<M> {
    /// Creates a new empty [`RuntimeMailbox`] without a host wake hook.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(MailboxInner {
                queue: Mutex::new(VecDeque::new()),
                available: Condvar::new(),
                wake_queued: AtomicBool::new(false),
                host_wake_pending: AtomicBool::new(false),
                wake_hook: Mutex::new(None),
            }),
        }
    }

    /// Creates a new [`RuntimeMailbox`] that invokes `hook` at most once per coalesced wake cycle
    /// whenever new events or wakes arrive.
    #[must_use]
    pub fn with_wake_hook(hook: impl Fn() + Send + Sync + 'static) -> Self {
        let mailbox = Self::new();
        mailbox.set_wake_hook(hook);
        mailbox
    }

    /// Installs a thread-safe event-loop wakeup, including work queued before registration.
    pub fn set_wake_hook(&self, hook: impl Fn() + Send + Sync + 'static) {
        *self
            .inner
            .wake_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(hook));
        if !self.is_empty() {
            self.inner.notify_host();
        }
    }

    // Snapshot the count, leaving deferred events ahead of concurrent arrivals.
    pub(crate) fn begin_turn(&self) -> usize {
        let queue = self
            .inner
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.inner.host_wake_pending.store(false, Ordering::Release);
        queue.len()
    }

    pub(crate) fn end_turn(&self) {
        let notify = {
            let queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            !queue.is_empty() && !self.inner.host_wake_pending.swap(true, Ordering::AcqRel)
        };
        if notify {
            self.inner.notify_host();
        }
    }

    /// Creates a cheaply cloneable, thread-safe [`MailboxSender`] targeting this mailbox.
    #[must_use]
    pub fn sender(&self) -> MailboxSender<M> {
        MailboxSender {
            inner: Arc::clone(&self.inner),
        }
    }

    /// Enqueues an application message and notifies waiting consumers.
    pub fn send(&self, message: M) {
        self.sender().send(message);
    }

    /// Enqueues a raw [`RuntimeEvent`], coalescing [`RuntimeEvent::Wake`] automatically.
    pub fn push_event(&self, event: RuntimeEvent<M>) {
        self.sender().push_event(event);
    }

    /// Signals a coalesced wake notification.
    pub fn request_wake(&self) {
        self.sender().wake();
    }

    /// Enqueues [`RuntimeEvent::ExitRequested`] and wakes waiting consumers.
    pub fn request_exit(&self) {
        self.sender().request_exit();
    }

    /// Returns `true` if a coalesced host wake notification is currently pending.
    #[must_use]
    pub fn is_wake_pending(&self) -> bool {
        self.inner.host_wake_pending.load(Ordering::Acquire)
            || self.inner.wake_queued.load(Ordering::Acquire)
    }

    /// Returns the number of events currently buffered in the mailbox.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Returns `true` if the mailbox has no queued events.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Pops a single event without blocking.
    pub fn try_pop(&self) -> Option<RuntimeEvent<M>> {
        let mut queue = self
            .inner
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let event = queue.pop_front();
        if let Some(RuntimeEvent::Wake) = event {
            self.inner.wake_queued.store(false, Ordering::Release);
        }
        if queue.is_empty() {
            self.inner.host_wake_pending.store(false, Ordering::Release);
        }
        event
    }

    /// Drains at most `max_events` queued events without blocking.
    ///
    /// Clears the coalesced wake flag once the queue becomes empty so subsequent arrivals re-arm
    /// the host wake hook without losing notifications.
    pub fn drain_budget(&self, max_events: usize) -> Vec<RuntimeEvent<M>> {
        if max_events == 0 {
            return Vec::new();
        }
        let mut queue = self
            .inner
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let count = queue.len().min(max_events);
        let mut drained = Vec::with_capacity(count);
        for _ in 0..count {
            if let Some(event) = queue.pop_front() {
                if matches!(event, RuntimeEvent::Wake) {
                    self.inner.wake_queued.store(false, Ordering::Release);
                }
                drained.push(event);
            }
        }
        if queue.is_empty() {
            self.inner.host_wake_pending.store(false, Ordering::Release);
        }
        drained
    }

    /// Drains queued events up to both `max_events` and `max_duration`, whichever limit hits first.
    pub fn drain_with_budget(
        &self,
        max_events: usize,
        max_duration: Duration,
    ) -> Vec<RuntimeEvent<M>> {
        if max_events == 0 {
            return Vec::new();
        }
        let deadline = Instant::now().checked_add(max_duration);
        let mut queue = self
            .inner
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut drained = Vec::with_capacity(queue.len().min(max_events));
        while drained.len() < max_events {
            if let Some(limit) = deadline {
                if !drained.is_empty() && Instant::now() >= limit {
                    break;
                }
            }
            if let Some(event) = queue.pop_front() {
                if matches!(event, RuntimeEvent::Wake) {
                    self.inner.wake_queued.store(false, Ordering::Release);
                }
                drained.push(event);
            } else {
                break;
            }
        }
        if queue.is_empty() {
            self.inner.host_wake_pending.store(false, Ordering::Release);
        }
        drained
    }

    /// Parks the calling thread on a condition variable until at least one event is queued or
    /// `timeout` elapses.
    ///
    /// Returns `true` if the mailbox is non-empty when returning.
    /// On WebAssembly this returns immediately to avoid blocking the browser.
    pub fn wait_for_event(&self, timeout: Duration) -> bool {
        if cfg!(target_arch = "wasm32") {
            return !self.is_empty();
        }
        let queue = self
            .inner
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !queue.is_empty() {
            return true;
        }
        let (queue, _) = self
            .inner
            .available
            .wait_timeout_while(queue, timeout, |q| q.is_empty())
            .unwrap_or_else(PoisonError::into_inner);
        !queue.is_empty()
    }
}

/// Cloneable producer handle for pushing events and coalesced wakes into a [`RuntimeMailbox`].
pub struct MailboxSender<M> {
    inner: Arc<MailboxInner<M>>,
}

impl<M> Clone for MailboxSender<M> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<M> fmt::Debug for MailboxSender<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailboxSender").finish()
    }
}

impl<M> MailboxSender<M> {
    /// Sends an application message to the runtime mailbox.
    pub fn send(&self, message: M) {
        self.push_event(RuntimeEvent::Message(message));
    }

    /// Requests a coalesced wake notification.
    ///
    /// Repeated calls before the consumer drains the wake produce only a single
    /// [`RuntimeEvent::Wake`] entry and at most one wake hook invocation.
    pub fn wake(&self) {
        self.push_event(RuntimeEvent::Wake);
    }

    /// Sends [`RuntimeEvent::ExitRequested`] to the runtime mailbox.
    pub fn request_exit(&self) {
        self.push_event(RuntimeEvent::ExitRequested);
    }

    /// Pushes a [`RuntimeEvent`] into the mailbox, coalescing duplicate wake events.
    pub fn push_event(&self, event: RuntimeEvent<M>) {
        let notify_hook = {
            let mut queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match event {
                RuntimeEvent::Wake => {
                    if self.inner.wake_queued.swap(true, Ordering::AcqRel) {
                        return;
                    }
                    queue.push_back(RuntimeEvent::Wake);
                }
                other => {
                    queue.push_back(other);
                }
            }
            !self.inner.host_wake_pending.swap(true, Ordering::AcqRel)
        };

        self.inner.available.notify_one();
        if notify_hook {
            self.inner.notify_host();
        }
    }
}

impl<M> MailboxInner<M> {
    fn notify_host(&self) {
        let hook = self
            .wake_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(hook) = hook {
            hook();
        }
    }
}
