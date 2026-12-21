//! Owned task descriptions ([`Task`]) and cooperative/preemptive cancellation handles
//! ([`AbortHandle`]).

use super::mailbox::{Room, WaitForRoom};
use super::{BlockingPool, Clock, Executor, MailboxSender, timer::TimerBackend};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Heap-allocated, pinned, `Send + 'static` future used by tasks and subscriptions.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

type AbortHook = Box<dyn FnOnce() + Send>;

struct AbortState {
    aborted: AtomicBool,
    hooks: Mutex<Vec<AbortHook>>,
}

/// Handle returned by [`Task::abortable`] (or created standalone) to cancel pending work.
///
/// Calling [`AbortHandle::abort`] marks the handle aborted and invokes all registered cancellation
/// hooks outside any internal lock, immediately dropping pending futures in the executor and
/// cancelling pending timers.
#[derive(Clone)]
pub struct AbortHandle {
    inner: Arc<AbortState>,
}

impl Default for AbortHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for AbortHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AbortHandle")
            .field("aborted", &self.is_aborted())
            .finish()
    }
}

impl AbortHandle {
    /// Creates a new active (non-aborted) [`AbortHandle`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(AbortState {
                aborted: AtomicBool::new(false),
                hooks: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Cancels every task attached to this handle.
    ///
    /// Calling `abort` multiple times is idempotent.
    pub fn abort(&self) {
        if self.inner.aborted.swap(true, Ordering::SeqCst) {
            return;
        }
        let hooks = {
            let mut guard = self
                .inner
                .hooks
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        for hook in hooks {
            hook();
        }
    }

    /// Returns `true` if [`Self::abort`] has been called on this handle (or any clone of it).
    #[must_use]
    pub fn is_aborted(&self) -> bool {
        self.inner.aborted.load(Ordering::Acquire)
    }

    /// Registers a one-shot hook that runs when [`Self::abort`] is called, or immediately if
    /// already aborted.
    pub(crate) fn on_abort(&self, hook: impl FnOnce() + Send + 'static) {
        if self.inner.aborted.load(Ordering::SeqCst) {
            hook();
            return;
        }
        let immediate = {
            let mut guard = self
                .inner
                .hooks
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.inner.aborted.load(Ordering::SeqCst) {
                Some(hook)
            } else {
                guard.push(Box::new(hook));
                None
            }
        };
        if let Some(run) = immediate {
            run();
        }
    }
}

pub(crate) struct Scheduler {
    pub executor: Arc<Executor>,
    pub blocking_pool: Arc<BlockingPool>,
    pub timers: TimerBackend,
    pub clock: Arc<dyn Clock>,
}

// Each job holds one ticket. A continuation takes its tickets before the source
// releases its own, so concurrent producers cannot complete a chain prematurely.
// Only successful completion releases a ticket. Cancellation never starts a tail.
struct Completion {
    remaining: AtomicUsize,
    tail: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
impl Completion {
    fn new(tail: Option<Box<dyn FnOnce() + Send>>) -> Arc<Self> {
        Arc::new(Self {
            remaining: AtomicUsize::new(1),
            tail: Mutex::new(tail),
        })
    }
    fn finish(&self) {
        if self.remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
            let tail = self
                .tail
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(run) = tail {
                run();
            }
        }
    }
}

type Emit<M> = Arc<dyn Fn(M, &[AbortHandle]) + Send + Sync>;
/// Producer endpoint for [`Task::stream`]. Sends are synchronous and preserve producer order.
pub struct TaskSender<M> {
    stream: std::sync::Weak<Stream<M>>,
}
struct Stream<M> {
    output: Output<M>,
    done: Arc<Completion>,
    open: Mutex<bool>,
}
impl<M> TaskSender<M> {
    /// Returns false after cancellation or completion. In-flight sends delay the chain tail.
    pub fn send(&self, message: M) -> bool {
        let Some(stream) = self.stream.upgrade() else {
            return false;
        };
        {
            let open = stream.open.lock().unwrap_or_else(PoisonError::into_inner);
            if !*open {
                return false;
            }
            stream.done.remaining.fetch_add(1, Ordering::Relaxed);
        }
        let sent = stream.output.send(message);
        stream.done.finish();
        sent
    }

    /// Waits until the runtime's queue has room, then behaves like [`Self::send`]. Use it in a
    /// stream that can produce faster than the UI drains, such as one reading from a peer.
    pub async fn send_when_ready(&self, message: M) -> bool
    where
        M: Send,
    {
        let Some(room) = self.stream.upgrade().map(|s| s.output.room.clone()) else {
            return false;
        };
        WaitForRoom::new(&*room).await;
        self.send(message)
    }
}
struct Output<M> {
    /// The mailbox the messages end in, however many maps they pass through.
    room: Arc<dyn Room>,
    emit: Emit<M>,
    aborts: Vec<AbortHandle>,
}
impl<M> Output<M> {
    fn send(&self, message: M) -> bool {
        if self.aborts.iter().any(AbortHandle::is_aborted) {
            return false;
        }
        (self.emit)(message, &self.aborts);
        true
    }
    fn deliver(self, value: M, done: Arc<Completion>) {
        if self.send(value) {
            done.finish();
        }
    }
}

type Job<M> = Box<dyn FnOnce(&Arc<Scheduler>, Output<M>, Arc<Completion>) + Send>;
/// Owned description of immediate, asynchronous, blocking, or delayed work.
pub struct Task<M> {
    jobs: Vec<Job<M>>,
}
impl<M> Default for Task<M> {
    fn default() -> Self {
        Self { jobs: Vec::new() }
    }
}
impl<M> fmt::Debug for Task<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Task")
            .field("job_count", &self.jobs.len())
            .finish()
    }
}
impl<M: Send + 'static> Task<M> {
    fn job(run: impl FnOnce(&Arc<Scheduler>, Output<M>, Arc<Completion>) + Send + 'static) -> Self {
        Self {
            jobs: vec![Box::new(run)],
        }
    }
    pub(crate) fn submit(self, scheduler: &Arc<Scheduler>, sender: MailboxSender<M>) {
        self.start(
            scheduler,
            Output {
                room: sender.room(),
                emit: Arc::new(move |m, _| sender.send(m)),
                aborts: vec![],
            },
            Completion::new(None),
        );
    }
    fn start(self, scheduler: &Arc<Scheduler>, out: Output<M>, done: Arc<Completion>) {
        done.remaining.fetch_add(self.jobs.len(), Ordering::Relaxed);
        for job in self.jobs {
            if out.aborts.iter().any(AbortHandle::is_aborted) {
                return;
            }
            job(
                scheduler,
                Output {
                    room: out.room.clone(),
                    emit: out.emit.clone(),
                    aborts: out.aborts.clone(),
                },
                done.clone(),
            );
        }
        done.finish();
    }
    /// Performs no work.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }
    /// Emits immediately on submission.
    #[must_use]
    pub fn done(message: M) -> Self {
        Self::job(move |_, out, done| out.deliver(message, done))
    }
    /// Maps the output of an asynchronous computation to a message.
    #[must_use]
    pub fn perform<F, T>(future: F, map: impl FnOnce(T) -> M + Send + 'static) -> Self
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        Self::stream(move |out| async move {
            out.send(map(future.await));
        })
    }
    /// Runs a cancellable producer until its future completes. Keep the sender
    /// inside the producer future. Use [`Self::abortable`] to stop a pending stream.
    #[must_use]
    pub fn stream<F: Future<Output = ()> + Send + 'static>(
        producer: impl FnOnce(TaskSender<M>) -> F + Send + 'static,
    ) -> Self {
        Self::job(move |s, out, done| {
            let aborts = out.aborts.clone();
            let stream = Arc::new(Stream {
                output: out,
                done,
                open: Mutex::new(true),
            });
            let sender = TaskSender {
                stream: Arc::downgrade(&stream),
            };
            let _handle = s.executor.spawn_with_aborts(
                Box::pin(async move {
                    producer(sender).await;
                    *stream.open.lock().unwrap_or_else(PoisonError::into_inner) = false;
                    if !stream.output.aborts.iter().any(AbortHandle::is_aborted) {
                        stream.done.finish();
                    }
                }),
                &aborts,
            );
        })
    }
    /// Offloads blocking work to the bounded worker pool.
    #[must_use]
    pub fn blocking(work: impl FnOnce() -> M + Send + 'static) -> Self {
        Self::job(move |s, out, done| {
            s.blocking_pool
                .spawn_abortable(out.aborts.clone(), move || out.deliver(work(), done))
        })
    }
    /// Emits after a delay on the runtime clock. An unrepresentable delay disables this job.
    #[must_use]
    pub fn after(duration: Duration, message: M) -> Self {
        Self::job(move |s, out, done| {
            let Some(at) = s.clock.now().checked_add(duration) else {
                return;
            };
            let aborts = out.aborts.clone();
            let id = s
                .timers
                .schedule_at(at, move |_| out.deliver(message, done));
            for handle in aborts {
                let weak = Arc::downgrade(s);
                handle.on_abort(move || {
                    if let Some(s) = weak.upgrade() {
                        s.timers.cancel(id);
                    }
                });
            }
        })
    }
    /// Submits all jobs concurrently.
    #[must_use]
    pub fn batch(tasks: impl IntoIterator<Item = Self>) -> Self {
        Self {
            jobs: tasks.into_iter().flat_map(|t| t.jobs).collect(),
        }
    }
    /// Starts a continuation for every emitted value, inheriting cancellation.
    #[must_use]
    pub fn then<N: Send + 'static>(
        self,
        next: impl Fn(M) -> Task<N> + Send + Sync + 'static,
    ) -> Task<N> {
        let next = Arc::new(next);
        Task::batch(self.jobs.into_iter().map(|job| {
            let next = next.clone();
            Task::job(move |s, out: Output<N>, done| {
                let weak = Arc::downgrade(s);
                let tickets = done.clone();
                let room = out.room.clone();
                let outer_room = out.room.clone();
                let emit = Arc::new(move |msg: M, aborts: &[AbortHandle]| {
                    if let Some(s) = weak.upgrade() {
                        tickets.remaining.fetch_add(1, Ordering::Relaxed);
                        let output = Output {
                            room: room.clone(),
                            emit: out.emit.clone(),
                            aborts: aborts.to_vec(),
                        };
                        next(msg).start(&s, output, tickets.clone());
                    }
                });
                job(
                    s,
                    Output {
                        room: outer_room,
                        emit,
                        aborts: out.aborts,
                    },
                    done,
                );
            })
        }))
    }
    /// Preserves the first task's messages and starts the second once all branches finish.
    #[must_use]
    pub fn chain(self, second: Self) -> Self {
        if self.is_empty() {
            return second;
        }
        if second.is_empty() {
            return self;
        }
        Self::job(move |s, out, done| {
            let weak = Arc::downgrade(s);
            let first = Output {
                room: out.room.clone(),
                emit: out.emit.clone(),
                aborts: out.aborts.clone(),
            };
            let gate = Completion::new(Some(Box::new(move || {
                if let Some(s) = weak.upgrade() {
                    second.start(&s, out, done);
                }
            })));
            self.start(s, first, gate);
        })
    }
    /// Transforms every output while preserving cancellation.
    #[must_use]
    pub fn map<N: Send + 'static>(self, map: impl Fn(M) -> N + Send + Sync + 'static) -> Task<N> {
        let map = Arc::new(map);
        Task::batch(self.jobs.into_iter().map(|job| {
            let map = map.clone();
            Task::job(move |s, out: Output<N>, done| {
                let emit =
                    Arc::new(move |msg, aborts: &[AbortHandle]| (out.emit)(map(msg), aborts));
                job(
                    s,
                    Output {
                        room: out.room,
                        emit,
                        aborts: out.aborts,
                    },
                    done,
                );
            })
        }))
    }
    /// Attaches one cancellation handle to all jobs, including continuations.
    #[must_use]
    pub fn abortable(self) -> (Self, AbortHandle) {
        let handle = AbortHandle::new();
        let jobs = self
            .jobs
            .into_iter()
            .map(|job| {
                let handle = handle.clone();
                Box::new(
                    move |s: &Arc<Scheduler>, mut out: Output<M>, done: Arc<Completion>| {
                        if !handle.is_aborted() {
                            out.aborts.push(handle);
                            job(s, out, done);
                        }
                    },
                ) as Job<M>
            })
            .collect();
        (Self { jobs }, handle)
    }
    /// Whether this task has no jobs.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }
    /// Number of independent jobs.
    #[must_use]
    pub fn len(&self) -> usize {
        self.jobs.len()
    }
}
