//! Thread-safe runtime mailbox with coalesced host wakeups and bounded drain budgets.

use crate::runtime::Instant;
use std::collections::VecDeque;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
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

/// Events a mailbox holds before `send_when_ready` waits.
const DEFAULT_CAPACITY: usize = 1024;

/// The waiting side of a mailbox, without its message type.
pub(crate) trait Room: Send + Sync {
    /// Ready once the queue holds fewer events than its capacity.
    /// `ticket` identifies the waiting future between polls.
    fn poll_room(&self, ticket: &mut Option<u64>, waker: &Waker) -> Poll<()>;
    /// Forgets a future that stopped waiting.
    fn leave(&self, ticket: u64);
}

/// Future that completes when a mailbox has room.
pub(crate) struct WaitForRoom<'a> {
    room: &'a dyn Room,
    ticket: Option<u64>,
}

impl<'a> WaitForRoom<'a> {
    pub(crate) fn new(room: &'a dyn Room) -> Self {
        Self { room, ticket: None }
    }
}

impl Drop for WaitForRoom<'_> {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket {
            self.room.leave(ticket);
        }
    }
}

impl Future for WaitForRoom<'_> {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        this.room.poll_room(&mut this.ticket, cx.waker())
    }
}

struct MailboxInner<M> {
    queue: Mutex<VecDeque<RuntimeEvent<M>>>,
    available: Condvar,
    closed: AtomicBool,
    /// Tracks whether a `RuntimeEvent::Wake` entry is already present in `queue`.
    wake_queued: AtomicBool,
    /// Tracks whether the external host wake hook has already been triggered since the last drain.
    host_wake_pending: AtomicBool,
    wake_hook: Mutex<Option<WakeHook>>,
    capacity: AtomicUsize,
    /// Producers waiting for room. Locked after `queue` when both are held.
    room_waiters: Mutex<Vec<(u64, Waker)>>,
    next_waiter: AtomicU64,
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
                closed: AtomicBool::new(false),
                wake_queued: AtomicBool::new(false),
                host_wake_pending: AtomicBool::new(false),
                wake_hook: Mutex::new(None),
                capacity: AtomicUsize::new(DEFAULT_CAPACITY),
                room_waiters: Mutex::new(Vec::new()),
                next_waiter: AtomicU64::new(0),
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

    /// Sets how many events may wait before `send_when_ready` pauses its producer (1024 by
    /// default, at least one). Plain `send` never waits and delivers every message
    /// while the mailbox exists.
    pub fn set_capacity(&self, capacity: usize) {
        self.inner
            .capacity
            .store(capacity.max(1), Ordering::Release);
        let len = self.len();
        self.inner.release_room(len);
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
        let len = queue.len();
        drop(queue);
        self.inner.release_room(len);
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
        let len = queue.len();
        drop(queue);
        self.inner.release_room(len);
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
        let len = queue.len();
        drop(queue);
        self.inner.release_room(len);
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

// Senders outlive the mailbox, so nobody may keep waiting for a drain that cannot happen.
impl<M> Drop for RuntimeMailbox<M> {
    fn drop(&mut self) {
        // Close and detach under the producer lock. A message or hook can itself own
        // a sender, so release both outside their locks, even if other senders live on.
        let queued = {
            let mut queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            self.inner.closed.store(true, Ordering::Release);
            std::mem::take(&mut *queue)
        };
        let hook = self
            .inner
            .wake_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        self.inner.capacity.store(usize::MAX, Ordering::Release);
        self.inner.release_room(0);
        drop((queued, hook));
    }
}

/// Cloneable producer handle for pushing events and coalesced wakes into a [`RuntimeMailbox`].
/// After the mailbox closes, sending releases the message immediately.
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

    /// Waits until the mailbox is below its capacity, then sends. Use it for data that arrives
    /// faster than the UI may drain it, such as a network stream, so the producer slows down
    /// instead of the queue growing without limit. Never call it from the UI thread's own
    /// work: only that thread makes room. Concurrent producers may each add one message
    /// beyond the capacity.
    pub async fn send_when_ready(&self, message: M)
    where
        M: Send,
    {
        WaitForRoom::new(&*self.inner).await;
        self.send(message);
    }

    pub(crate) fn room(&self) -> Arc<dyn Room>
    where
        M: Send + 'static,
    {
        self.inner.clone()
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
            if self.inner.closed.load(Ordering::Acquire) {
                return;
            }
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

impl<M: Send> Room for MailboxInner<M> {
    fn poll_room(&self, ticket: &mut Option<u64>, waker: &Waker) -> Poll<()> {
        let queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if queue.len() < self.capacity.load(Ordering::Acquire) {
            return Poll::Ready(());
        }
        let mut waiters = self
            .room_waiters
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // One entry per waiting future: `will_wake` alone may miss that two wakers are the same.
        let id = *ticket.get_or_insert_with(|| self.next_waiter.fetch_add(1, Ordering::Relaxed));
        match waiters.iter_mut().find(|(held, _)| *held == id) {
            Some((_, held)) => held.clone_from(waker),
            None => waiters.push((id, waker.clone())),
        }
        Poll::Pending
    }

    fn leave(&self, ticket: u64) {
        self.room_waiters
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(held, _)| *held != ticket);
    }
}

impl<M> MailboxInner<M> {
    // Called without the queue lock, since a waker may push into this mailbox.
    fn release_room(&self, len: usize) {
        if len >= self.capacity.load(Ordering::Acquire) {
            return;
        }
        let waiters = std::mem::take(
            &mut *self
                .room_waiters
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for (_, waker) in waiters {
            waker.wake();
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    fn poll<F: Future + Send>(future: Pin<&mut F>) -> Poll<F::Output> {
        future.poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn a_stalled_consumer_holds_a_paced_producer_at_the_capacity() {
        let mailbox = RuntimeMailbox::new();
        mailbox.set_capacity(8);
        let sender = mailbox.sender();
        let mut accepted = 0u32;
        for i in 0..1_000_000u32 {
            let mut send = std::pin::pin!(sender.send_when_ready(i));
            if poll(send.as_mut()).is_pending() {
                break;
            }
            accepted += 1;
        }
        assert_eq!((accepted, mailbox.len()), (8, 8));
        let mut waiting = std::pin::pin!(sender.send_when_ready(8));
        for _ in 0..100 {
            assert!(poll(waiting.as_mut()).is_pending());
        }
        assert_eq!(
            mailbox.inner.room_waiters.lock().map(|w| w.len()).ok(),
            Some(1)
        );
        // A producer that gives up leaves nothing behind.
        {
            let mut given_up = std::pin::pin!(sender.send_when_ready(9));
            assert!(poll(given_up.as_mut()).is_pending());
        }
        assert_eq!(
            mailbox.inner.room_waiters.lock().map(|w| w.len()).ok(),
            Some(1)
        );
        // Draining makes room, and the waiting message is delivered after the queued ones.
        assert_eq!(mailbox.try_pop(), Some(RuntimeEvent::Message(0)));
        assert!(poll(waiting.as_mut()).is_ready());
        assert_eq!(mailbox.drain_budget(100).len(), 8);
        // The plain send never waits or drops.
        for i in 0..100 {
            sender.send(i);
        }
        assert_eq!(mailbox.len(), 100);
    }
}
