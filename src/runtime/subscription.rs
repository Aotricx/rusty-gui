//! Declarative [`Subscription`] recipes, cooperative [`Cancellation`] tokens, and identity-based
//! [`SubscriptionManager`] reconciliation.

use crate::runtime::Instant;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use crate::event::Event;
use crate::runtime::clock::{Clock, FakeClock, SystemClock};
use crate::runtime::executor::Executor;
use crate::runtime::mailbox::{MailboxSender, Room, WaitForRoom};
use crate::runtime::task::BoxFuture;
use crate::runtime::timer::{TimerBackend, TimerId, TimerQueue, TimerThread, recurring_deadline};

/// Deterministic 64-bit FNV-1a hasher so configuration fingerprints are stable across runs.
struct FnvHasher(u64);

impl FnvHasher {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    const fn new() -> Self {
        Self(Self::OFFSET_BASIS)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }
}

fn fingerprint_of<T: Hash>(kind_tag: u8, config: &T) -> u64 {
    let mut hasher = FnvHasher::new();
    kind_tag.hash(&mut hasher);
    config.hash(&mut hasher);
    hasher.finish()
}

fn mix_fingerprint<T: Hash>(base: u64, extra: &T) -> u64 {
    let mut hasher = FnvHasher::new();
    base.hash(&mut hasher);
    extra.hash(&mut hasher);
    hasher.finish()
}

/// Stable identity of a declarative subscription source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SubscriptionId(pub u64);

impl SubscriptionId {
    /// Derives a deterministic [`SubscriptionId`] by hashing any [`Hash`]able value.
    #[must_use]
    pub fn from_hash(value: impl Hash) -> Self {
        let mut hasher = FnvHasher::new();
        value.hash(&mut hasher);
        Self(hasher.finish())
    }
}

type CancelHook = Box<dyn FnOnce() + Send>;

struct CancelWaiters {
    /// One waker for each pending [`CancelledFuture`], removed when it is dropped.
    wakers: Vec<(u64, Waker)>,
    next_key: u64,
    hooks: Vec<CancelHook>,
}

struct CancellationInner {
    cancelled: AtomicBool,
    waiters: Mutex<CancelWaiters>,
}

/// Cooperative cancellation token passed to [`Subscription::worker`] futures.
///
/// Workers can poll [`Cancellation::is_cancelled`] or asynchronously await
/// [`Cancellation::cancelled`] to shut down immediately when a subscription is removed or
/// restarted.
#[derive(Clone)]
pub struct Cancellation {
    inner: Arc<CancellationInner>,
}

impl Default for Cancellation {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Cancellation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cancellation")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

impl Cancellation {
    /// Creates an active (non-cancelled) [`Cancellation`] token.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(CancellationInner {
                cancelled: AtomicBool::new(false),
                waiters: Mutex::new(CancelWaiters {
                    wakers: Vec::new(),
                    next_key: 0,
                    hooks: Vec::new(),
                }),
            }),
        }
    }

    /// Marks this token cancelled, waking all awaiting [`CancelledFuture`]s and invoking registered
    /// teardown hooks outside any lock.
    pub fn cancel(&self) {
        if self.inner.cancelled.swap(true, Ordering::SeqCst) {
            return;
        }
        let (wakers, hooks) = {
            let mut guard = self
                .inner
                .waiters
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (
                std::mem::take(&mut guard.wakers),
                std::mem::take(&mut guard.hooks),
            )
        };
        for hook in hooks {
            hook();
        }
        for (_, waker) in wakers {
            waker.wake();
        }
    }

    /// Returns `true` once [`Self::cancel`] has been called.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::Acquire)
    }

    /// Returns a future that resolves as soon as this token is cancelled.
    #[must_use]
    pub fn cancelled(&self) -> CancelledFuture {
        CancelledFuture {
            inner: Arc::clone(&self.inner),
            key: None,
        }
    }

    /// Registers a one-shot callback to run when [`Self::cancel`] is triggered, or immediately if
    /// cancellation has already occurred.
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) {
        if self.inner.cancelled.load(Ordering::SeqCst) {
            hook();
            return;
        }
        let immediate = {
            let mut guard = self
                .inner
                .waiters
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.inner.cancelled.load(Ordering::SeqCst) {
                Some(hook)
            } else {
                guard.hooks.push(Box::new(hook));
                None
            }
        };
        if let Some(run) = immediate {
            run();
        }
    }
}

/// Future returned by [`Cancellation::cancelled`] that completes when cancellation is triggered.
pub struct CancelledFuture {
    inner: Arc<CancellationInner>,
    key: Option<u64>,
}

impl Drop for CancelledFuture {
    fn drop(&mut self) {
        if let Some(key) = self.key {
            self.inner
                .waiters
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .wakers
                .retain(|(k, _)| *k != key);
        }
    }
}

impl fmt::Debug for CancelledFuture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CancelledFuture")
            .field("cancelled", &self.inner.cancelled.load(Ordering::Acquire))
            .finish()
    }
}

impl Future for CancelledFuture {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if this.inner.cancelled.load(Ordering::Acquire) {
            return Poll::Ready(());
        }
        let mut guard = this
            .inner
            .waiters
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if this.inner.cancelled.load(Ordering::Acquire) {
            return Poll::Ready(());
        }
        let key = *this.key.get_or_insert_with(|| {
            guard.next_key += 1;
            guard.next_key
        });
        match guard.wakers.iter_mut().find(|(k, _)| *k == key) {
            Some((_, waker)) => waker.clone_from(cx.waker()),
            None => guard.wakers.push((key, cx.waker().clone())),
        }
        Poll::Pending
    }
}

/// Generation-gated message sink passed to [`Subscription::worker`] tasks.
///
/// Any message sent after the owning subscription generation has been removed or superseded is
/// discarded automatically and [`Self::send`] returns `false`.
pub struct SubscriptionSender<M> {
    room: Arc<dyn Room>,
    emit: Arc<dyn Fn(M) -> bool + Send + Sync>,
}

impl<M> Clone for SubscriptionSender<M> {
    fn clone(&self) -> Self {
        Self {
            room: Arc::clone(&self.room),
            emit: Arc::clone(&self.emit),
        }
    }
}

impl<M> fmt::Debug for SubscriptionSender<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubscriptionSender").finish()
    }
}

impl<M: Send + 'static> SubscriptionSender<M> {
    fn gated(alive: Arc<AtomicBool>, mailbox: MailboxSender<M>) -> Self {
        Self {
            room: mailbox.room(),
            emit: Arc::new(move |msg| {
                if !alive.load(Ordering::Acquire) {
                    return false;
                }
                mailbox.send(msg);
                true
            }),
        }
    }

    /// Sends a message to the runtime mailbox if this subscription generation is still active.
    ///
    /// Returns `true` if delivered, or `false` if dropped because the subscription was cancelled
    /// or restarted.
    pub fn send(&self, message: M) -> bool {
        (self.emit)(message)
    }

    /// Waits until the runtime's queue has room, then behaves like [`Self::send`]. A worker
    /// reading a socket or a terminal should send this way, so a fast peer is slowed to the
    /// speed of the UI instead of filling memory.
    pub async fn send_when_ready(&self, message: M) -> bool {
        WaitForRoom::new(&*self.room).await;
        self.send(message)
    }

    fn contramap<I: Send + 'static>(
        self,
        mapper: Arc<dyn Fn(I) -> M + Send + Sync>,
    ) -> SubscriptionSender<I> {
        SubscriptionSender {
            room: self.room,
            emit: Arc::new(move |input| (self.emit)(mapper(input))),
        }
    }
}

/// How the window's key bindings treated a key event delivered to subscriptions.
///
/// Subscriptions are raw event taps: they see every key press, including presses that an
/// installed key binding consumed (a matched action or a pending multi-key sequence). Use
/// [`Subscription::keyboard_with_handling`] to learn which, and skip presses the bindings
/// already acted on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyHandling {
    /// No binding consumed the event (also used for every non-key event).
    #[default]
    Unhandled,
    /// A key binding matched the press or is waiting for the rest of its sequence, so the
    /// focused widget does not receive it.
    ConsumedByBinding,
}

type EventFilter<M> = Box<dyn Fn(&Event, KeyHandling) -> Option<M> + Send + Sync>;
type WorkerFactory<M> =
    Box<dyn FnOnce(SubscriptionSender<M>, Cancellation) -> BoxFuture<()> + Send>;

const KIND_EVERY: u8 = 1;
const KIND_EVENTS: u8 = 2;
const KIND_KEYBOARD: u8 = 3;
const KIND_POINTER: u8 = 4;
const KIND_FRAMES: u8 = 5;
const KIND_WORKER: u8 = 6;

enum Recipe<M> {
    Every {
        id: SubscriptionId,
        config_fingerprint: u64,
        interval: Duration,
        emit: Box<dyn Fn(Instant) -> M + Send + Sync>,
    },
    Events {
        id: SubscriptionId,
        config_fingerprint: u64,
        filter: EventFilter<M>,
    },
    Worker {
        id: SubscriptionId,
        config_fingerprint: u64,
        start: WorkerFactory<M>,
    },
}

impl<M> Recipe<M> {
    fn id(&self) -> SubscriptionId {
        match self {
            Self::Every { id, .. } | Self::Events { id, .. } | Self::Worker { id, .. } => *id,
        }
    }

    fn config_fingerprint(&self) -> u64 {
        match self {
            Self::Every {
                config_fingerprint, ..
            }
            | Self::Events {
                config_fingerprint, ..
            }
            | Self::Worker {
                config_fingerprint, ..
            } => *config_fingerprint,
        }
    }

    fn mix_config<C: Hash>(&mut self, config: &C) {
        match self {
            Self::Every {
                config_fingerprint, ..
            }
            | Self::Events {
                config_fingerprint, ..
            }
            | Self::Worker {
                config_fingerprint, ..
            } => {
                *config_fingerprint = mix_fingerprint(*config_fingerprint, config);
            }
        }
    }
}

/// Declarative description of ongoing external event sources (timers, UI events, async workers).
///
/// Reconciled against running sources by `(SubscriptionId, config_fingerprint)` after each state
/// update.
pub struct Subscription<M> {
    recipes: Vec<Recipe<M>>,
}

impl<M> Default for Subscription<M> {
    fn default() -> Self {
        Self {
            recipes: Vec::new(),
        }
    }
}

impl<M> fmt::Debug for Subscription<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Subscription")
            .field("recipe_count", &self.recipes.len())
            .finish()
    }
}

impl<M: Send + 'static> Subscription<M> {
    /// Returns an empty subscription producing no messages.
    #[must_use]
    pub fn none() -> Self {
        Self {
            recipes: Vec::new(),
        }
    }

    /// Combines multiple subscriptions into a single composite declaration.
    #[must_use]
    pub fn batch(subscriptions: impl IntoIterator<Item = Self>) -> Self {
        let mut recipes = Vec::new();
        for mut sub in subscriptions {
            recipes.append(&mut sub.recipes);
        }
        Self { recipes }
    }

    /// Emits a message every `interval`, automatically fingerprinting `interval` so changing it
    /// restarts the timer with a fresh generation. Zero and unrepresentable intervals
    /// are disabled and diagnosed during reconciliation.
    #[must_use]
    pub fn every(
        id: SubscriptionId,
        interval: Duration,
        emit: impl Fn(Instant) -> M + Send + Sync + 'static,
    ) -> Self {
        let config_fingerprint = fingerprint_of(KIND_EVERY, &interval.as_nanos());
        Self {
            recipes: vec![Recipe::Every {
                id,
                config_fingerprint,
                interval,
                emit: Box::new(emit),
            }],
        }
    }

    /// Subscribes to platform-neutral UI [`Event`]s filtered into optional messages.
    #[must_use]
    pub fn events(
        id: SubscriptionId,
        filter: impl Fn(&Event) -> Option<M> + Send + Sync + 'static,
    ) -> Self {
        Self::events_with_config(id, 0u64, filter)
    }

    /// Subscribes to UI [`Event`]s with an explicit configuration value hashed into its fingerprint.
    #[must_use]
    pub fn events_with_config(
        id: SubscriptionId,
        config: impl Hash,
        filter: impl Fn(&Event) -> Option<M> + Send + Sync + 'static,
    ) -> Self {
        let config_fingerprint = fingerprint_of(KIND_EVENTS, &config);
        Self {
            recipes: vec![Recipe::Events {
                id,
                config_fingerprint,
                filter: Box::new(move |event, _| filter(event)),
            }],
        }
    }

    /// Convenience subscription receiving only keyboard and text input events.
    #[must_use]
    pub fn keyboard(
        id: SubscriptionId,
        filter: impl Fn(&Event) -> Option<M> + Send + Sync + 'static,
    ) -> Self {
        let config_fingerprint = fingerprint_of(KIND_KEYBOARD, &0u64);
        Self {
            recipes: vec![Recipe::Events {
                id,
                config_fingerprint,
                filter: Box::new(move |event, _| match event {
                    Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_) => {
                        filter(event)
                    }
                    _ => None,
                }),
            }],
        }
    }

    /// Like [`Self::keyboard`], additionally telling the filter whether a key binding consumed
    /// the press ([`KeyHandling::ConsumedByBinding`]).
    #[must_use]
    pub fn keyboard_with_handling(
        id: SubscriptionId,
        filter: impl Fn(&Event, KeyHandling) -> Option<M> + Send + Sync + 'static,
    ) -> Self {
        let config_fingerprint = fingerprint_of(KIND_KEYBOARD, &1u64);
        Self {
            recipes: vec![Recipe::Events {
                id,
                config_fingerprint,
                filter: Box::new(move |event, handling| match event {
                    Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_) => {
                        filter(event, handling)
                    }
                    _ => None,
                }),
            }],
        }
    }

    /// Convenience subscription receiving only pointer movement and button events.
    #[must_use]
    pub fn pointer(
        id: SubscriptionId,
        filter: impl Fn(&Event) -> Option<M> + Send + Sync + 'static,
    ) -> Self {
        let config_fingerprint = fingerprint_of(KIND_POINTER, &0u64);
        Self {
            recipes: vec![Recipe::Events {
                id,
                config_fingerprint,
                filter: Box::new(move |event, _| match event {
                    Event::PointerMove(_) | Event::PointerDown { .. } | Event::PointerUp { .. } => {
                        filter(event)
                    }
                    _ => None,
                }),
            }],
        }
    }

    /// Convenience subscription receiving animation frame ticks (`Event::Tick`).
    #[must_use]
    pub fn frames(id: SubscriptionId, emit: impl Fn(f32) -> M + Send + Sync + 'static) -> Self {
        let config_fingerprint = fingerprint_of(KIND_FRAMES, &0u64);
        Self {
            recipes: vec![Recipe::Events {
                id,
                config_fingerprint,
                filter: Box::new(move |event, _| match event {
                    Event::Tick { dt_ms } => Some(emit(*dt_ms)),
                    _ => None,
                }),
            }],
        }
    }

    /// Spawns a long-lived async worker identified by `id`.
    ///
    /// Preserved across repeated reconciliations while `id` and configuration remain unchanged.
    #[must_use]
    pub fn worker(
        id: SubscriptionId,
        start: impl FnOnce(SubscriptionSender<M>, Cancellation) -> BoxFuture<()> + Send + 'static,
    ) -> Self {
        Self::worker_with_config(id, 0u64, start)
    }

    /// Spawns a long-lived async worker whose lifecycle is keyed by `(id, hash(config))`.
    ///
    /// Changing `config` cancels the previous generation and starts a fresh worker.
    #[must_use]
    pub fn worker_with_config(
        id: SubscriptionId,
        config: impl Hash,
        start: impl FnOnce(SubscriptionSender<M>, Cancellation) -> BoxFuture<()> + Send + 'static,
    ) -> Self {
        let config_fingerprint = fingerprint_of(KIND_WORKER, &config);
        Self {
            recipes: vec![Recipe::Worker {
                id,
                config_fingerprint,
                start: Box::new(start),
            }],
        }
    }

    /// Mixes additional configuration data into the fingerprint of every recipe in this
    /// subscription so changing that configuration restarts the corresponding sources.
    #[must_use]
    pub fn with_config(mut self, config: impl Hash) -> Self {
        for recipe in &mut self.recipes {
            recipe.mix_config(&config);
        }
        self
    }

    /// Transforms every message emitted by this subscription while preserving identities and
    /// configuration fingerprints.
    #[must_use]
    pub fn map<N: Send + 'static>(
        self,
        map: impl Fn(M) -> N + Send + Sync + 'static,
    ) -> Subscription<N> {
        let mapper: Arc<dyn Fn(M) -> N + Send + Sync> = Arc::new(map);
        let recipes = self
            .recipes
            .into_iter()
            .map(|recipe| {
                let mapper = Arc::clone(&mapper);
                match recipe {
                    Recipe::Every {
                        id,
                        config_fingerprint,
                        interval,
                        emit,
                    } => Recipe::Every {
                        id,
                        config_fingerprint,
                        interval,
                        emit: Box::new(move |instant| mapper(emit(instant))),
                    },
                    Recipe::Events {
                        id,
                        config_fingerprint,
                        filter,
                    } => Recipe::Events {
                        id,
                        config_fingerprint,
                        filter: Box::new(move |event, h| filter(event, h).map(|m| mapper(m))),
                    },
                    Recipe::Worker {
                        id,
                        config_fingerprint,
                        start,
                    } => Recipe::Worker {
                        id,
                        config_fingerprint,
                        start: Box::new(move |sender_n, cancel| {
                            let sender_m = sender_n.contramap(mapper);
                            start(sender_m, cancel)
                        }),
                    },
                }
            })
            .collect();
        Subscription { recipes }
    }

    /// Returns `true` if this subscription declares no recipes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
    }

    /// Returns the number of recipes declared in this subscription.
    #[must_use]
    pub fn len(&self) -> usize {
        self.recipes.len()
    }
}

/// Diagnostic emitted when a subscription declaration violates an invariant (such as duplicate IDs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionDiagnostic {
    /// Offending subscription identifier.
    pub id: SubscriptionId,
    /// Human-readable diagnostic description.
    pub message: String,
}

/// Structured summary of actions taken by [`SubscriptionManager::reconcile`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Newly started subscriptions as `(id, generation)`.
    pub started: Vec<(SubscriptionId, u64)>,
    /// Unchanged subscriptions preserved in place as `(id, generation)`.
    pub preserved: Vec<(SubscriptionId, u64)>,
    /// Subscriptions restarted due to changed configuration as `(id, old_gen, new_gen)`.
    pub restarted: Vec<(SubscriptionId, u64, u64)>,
    /// Subscriptions removed and cancelled as `(id, old_gen)`.
    pub removed: Vec<(SubscriptionId, u64)>,
    /// Diagnostics emitted during reconciliation (e.g., duplicate [`SubscriptionId`]).
    pub diagnostics: Vec<SubscriptionDiagnostic>,
}

struct ActiveSubscription<M> {
    config_fingerprint: u64,
    generation: u64,
    alive: Arc<AtomicBool>,
    cancellation: Cancellation,
    timer_id: Option<TimerId>,
    event_filter: Option<EventFilter<M>>,
}

/// Reconciles declarative [`Subscription`] trees against live timers, event filters, and async
/// workers by `(SubscriptionId, config_fingerprint)`.
pub struct SubscriptionManager<M: Send + 'static> {
    executor: Arc<Executor>,
    clock: Arc<dyn Clock>,
    timers: TimerBackend,
    mailbox: MailboxSender<M>,
    active: HashMap<SubscriptionId, ActiveSubscription<M>>,
    /// Tracks active subscription declaration order for deterministic event dispatch.
    order: Vec<SubscriptionId>,
    next_generation: u64,
}

impl<M: Send + 'static> fmt::Debug for SubscriptionManager<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubscriptionManager")
            .field("active_count", &self.active.len())
            .field("next_generation", &self.next_generation)
            .finish()
    }
}

impl<M: Send + 'static> SubscriptionManager<M> {
    /// Creates a real-time [`SubscriptionManager`] backed by [`SystemClock`] and [`TimerThread`].
    #[must_use]
    pub fn new(
        executor: Arc<Executor>,
        timers: Arc<TimerThread>,
        mailbox: MailboxSender<M>,
    ) -> Self {
        Self::new_with_backend(
            executor,
            Arc::new(SystemClock::new()),
            TimerBackend::Threaded(timers),
            mailbox,
        )
    }

    /// Creates a deterministic [`SubscriptionManager`] driven by a [`FakeClock`] and an in-memory
    /// [`TimerQueue`].
    #[must_use]
    pub fn new_deterministic(
        executor: Arc<Executor>,
        clock: FakeClock,
        mailbox: MailboxSender<M>,
    ) -> Self {
        Self::new_with_backend(
            executor,
            Arc::new(clock),
            TimerBackend::Deterministic(Arc::new(Mutex::new(TimerQueue::new()))),
            mailbox,
        )
    }

    pub(crate) fn new_with_backend(
        executor: Arc<Executor>,
        clock: Arc<dyn Clock>,
        timers: TimerBackend,
        mailbox: MailboxSender<M>,
    ) -> Self {
        Self {
            executor,
            clock,
            timers,
            mailbox,
            active: HashMap::new(),
            order: Vec::new(),
            next_generation: 1,
        }
    }

    /// Reconciles the currently running subscriptions against `desired`.
    ///
    /// - New IDs are started once with a fresh generation.
    /// - Existing IDs with matching `config_fingerprint` are preserved without restart.
    /// - Existing IDs with changed `config_fingerprint` are cancelled and restarted with a new
    ///   generation; late messages from the old generation are dropped.
    /// - Missing IDs are cancelled and late messages are dropped.
    /// - Duplicate IDs within `desired` emit a [`SubscriptionDiagnostic`] and ignore duplicates.
    pub fn reconcile(&mut self, desired: Subscription<M>) -> ReconcileReport {
        let mut report = ReconcileReport::default();
        let mut seen = HashSet::new();
        let mut desired_order = Vec::new();
        let mut deduplicated = Vec::new();

        for recipe in desired.recipes {
            let id = recipe.id();
            if let Recipe::Every { interval, .. } = &recipe {
                if recurring_deadline(self.clock.now(), *interval).is_none() {
                    report.diagnostics.push(SubscriptionDiagnostic {
                        id,
                        message: "invalid timer interval".into(),
                    });
                    continue;
                }
            }
            if !seen.insert(id) {
                report.diagnostics.push(SubscriptionDiagnostic {
                    id,
                    message: format!(
                        "duplicate SubscriptionId({}) ignored during reconciliation",
                        id.0
                    ),
                });
                continue;
            }
            desired_order.push(id);
            deduplicated.push(recipe);
        }

        // Remove subscriptions no longer present in `desired`.
        let to_remove: Vec<SubscriptionId> = self
            .active
            .keys()
            .copied()
            .filter(|id| !seen.contains(id))
            .collect();
        for id in to_remove {
            if let Some(entry) = self.active.remove(&id) {
                let old_gen = entry.generation;
                self.stop_entry(entry);
                report.removed.push((id, old_gen));
            }
        }

        // Start, preserve, or restart desired recipes.
        for recipe in deduplicated {
            let id = recipe.id();
            let fingerprint = recipe.config_fingerprint();

            enum Action {
                Start,
                Preserve(u64),
                Restart(u64),
            }

            let action = match self.active.get(&id) {
                None => Action::Start,
                Some(existing) if existing.config_fingerprint == fingerprint => {
                    Action::Preserve(existing.generation)
                }
                Some(existing) => Action::Restart(existing.generation),
            };

            match action {
                Action::Start => {
                    let entry = self.start_recipe(recipe);
                    let generation = entry.generation;
                    self.active.insert(id, entry);
                    report.started.push((id, generation));
                }
                Action::Preserve(generation) => {
                    // Refresh event filter closures in place while preserving generation & identity.
                    if let Recipe::Events { filter, .. } = recipe {
                        if let Some(existing) = self.active.get_mut(&id) {
                            existing.event_filter = Some(filter);
                        }
                    }
                    report.preserved.push((id, generation));
                }
                Action::Restart(old_gen) => {
                    if let Some(old_entry) = self.active.remove(&id) {
                        self.stop_entry(old_entry);
                    }
                    let new_entry = self.start_recipe(recipe);
                    let new_gen = new_entry.generation;
                    self.active.insert(id, new_entry);
                    report.restarted.push((id, old_gen, new_gen));
                }
            }
        }

        self.order = desired_order;
        report
    }

    /// Dispatches a platform-neutral UI [`Event`] through all active event subscriptions in
    /// declaration order, forwarding matched messages into the mailbox.
    ///
    /// Returns the number of messages emitted.
    pub fn dispatch_event(&self, event: &Event) -> usize {
        self.dispatch_event_with(event, KeyHandling::Unhandled)
    }

    /// Like [`Self::dispatch_event`], reporting how key bindings treated `event`.
    pub fn dispatch_event_with(&self, event: &Event, handling: KeyHandling) -> usize {
        let mut emitted = 0usize;
        for id in &self.order {
            if let Some(entry) = self.active.get(id) {
                if !entry.alive.load(Ordering::Acquire) {
                    continue;
                }
                if let Some(filter) = &entry.event_filter {
                    if let Some(msg) = filter(event, handling) {
                        self.mailbox.send(msg);
                        emitted += 1;
                    }
                }
            }
        }
        emitted
    }

    /// Fires any deterministic interval timers due at or before the current [`Clock::now`].
    ///
    /// No-op when backed by a real-time [`TimerThread`]. Returns the number of timer fires run.
    pub fn poll_deterministic_timers(&self) -> usize {
        self.timers.poll_deterministic(self.clock.now(), 10_000)
    }

    /// Returns the number of currently active subscriptions.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Returns the current generation number of an active subscription, if present.
    #[must_use]
    pub fn generation(&self, id: SubscriptionId) -> Option<u64> {
        self.active.get(&id).map(|entry| entry.generation)
    }

    /// Cancels and removes all currently active subscriptions.
    pub fn clear(&mut self) {
        let entries: Vec<ActiveSubscription<M>> =
            self.active.drain().map(|(_, entry)| entry).collect();
        self.order.clear();
        for entry in entries {
            self.stop_entry(entry);
        }
    }

    fn alloc_generation(&mut self) -> u64 {
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        generation
    }

    fn start_recipe(&mut self, recipe: Recipe<M>) -> ActiveSubscription<M> {
        let generation = self.alloc_generation();
        let alive = Arc::new(AtomicBool::new(true));
        let cancellation = Cancellation::new();

        match recipe {
            Recipe::Every {
                config_fingerprint,
                interval,
                emit,
                ..
            } => {
                let first_deadline = recurring_deadline(self.clock.now(), interval);
                let alive_flag = Arc::clone(&alive);
                let mailbox = self.mailbox.clone();

                let timer_id = first_deadline.map(|first_deadline| {
                    self.timers
                        .schedule_repeating(first_deadline, interval, move |instant| {
                            if !alive_flag.load(Ordering::Acquire) {
                                return false;
                            }
                            mailbox.send(emit(instant));
                            true
                        })
                });

                ActiveSubscription {
                    config_fingerprint,
                    generation,
                    alive,
                    cancellation,
                    timer_id,
                    event_filter: None,
                }
            }
            Recipe::Events {
                config_fingerprint,
                filter,
                ..
            } => ActiveSubscription {
                config_fingerprint,
                generation,
                alive,
                cancellation,
                timer_id: None,
                event_filter: Some(filter),
            },
            Recipe::Worker {
                config_fingerprint,
                start,
                ..
            } => {
                let sender = SubscriptionSender::gated(Arc::clone(&alive), self.mailbox.clone());
                let future = start(sender, cancellation.clone());
                let _handle = self.executor.spawn(future);

                ActiveSubscription {
                    config_fingerprint,
                    generation,
                    alive,
                    cancellation,
                    timer_id: None,
                    event_filter: None,
                }
            }
        }
    }

    fn stop_entry(&self, entry: ActiveSubscription<M>) {
        // Flip the generation gate BEFORE cancelling so any concurrent emission is dropped.
        entry.alive.store(false, Ordering::Release);
        if let Some(timer_id) = entry.timer_id {
            self.timers.cancel(timer_id);
        }
        entry.cancellation.cancel();
    }
}

impl<M: Send + 'static> Drop for SubscriptionManager<M> {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_for_cancellation_keeps_one_waker_per_live_future() {
        let token = Cancellation::new();
        let waiting = || token.inner.waiters.lock().map(|w| w.wakers.len()).ok();
        let mut cx = Context::from_waker(Waker::noop());
        let mut long_lived = token.cancelled();
        for _ in 0..10_000 {
            assert!(Pin::new(&mut long_lived).poll(&mut cx).is_pending());
        }
        assert_eq!(waiting(), Some(1));
        // A select loop makes a new future for every message.
        for _ in 0..10_000 {
            let mut short = token.cancelled();
            assert!(Pin::new(&mut short).poll(&mut cx).is_pending());
        }
        assert_eq!(waiting(), Some(1));
        token.cancel();
        assert!(Pin::new(&mut long_lived).poll(&mut cx).is_ready());
    }
}
