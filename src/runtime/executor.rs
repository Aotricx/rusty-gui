//! Pure-`std` wake-driven asynchronous [`Executor`] built on safe [`std::task::Wake`].
//!
//! Uses an explicit five-state atomic machine (`IDLE`, `QUEUED`, `POLLING`, `POLLING_WOKEN`,
//! `COMPLETE`) with zero `unsafe` code to guarantee:
//! - A future is never polled concurrently.
//! - A completed future is never polled again.
//! - No scheduler or task lock is held while polling or dropping a future.
//! - Wakes arriving during `Future::poll` are coalesced and never lost.
//! - Cancellation drops pending futures promptly without leaking resources.
//! - Dropping the [`Executor`] cleanly joins all worker threads without hanging.

use std::collections::VecDeque;
use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, JoinHandle};

use crate::runtime::task::{AbortHandle, BoxFuture};

/// Task is parked waiting for an external wake.
const STATE_IDLE: u8 = 0;
/// Task is sitting in the ready queue awaiting a worker thread.
const STATE_QUEUED: u8 = 1;
/// A worker thread currently has exclusive ownership of the future and is polling it.
const STATE_POLLING: u8 = 2;
/// A wake occurred while the worker thread was polling; must be re-enqueued if `Pending`.
const STATE_POLLING_WOKEN: u8 = 3;
/// Task finished (`Poll::Ready`) or was cancelled; future has been dropped and will never repoll.
const STATE_COMPLETE: u8 = 4;

struct ExecutorInner {
    #[cfg(target_arch = "wasm32")]
    sleeping: AtomicBool,
    ready: Mutex<VecDeque<Arc<Runnable>>>,
    available: Condvar,
    stopping: AtomicBool,
    next_id: AtomicU64,
    /// Registry of every spawned task; only populated by manually stepped executors.
    registry: Option<Mutex<Vec<Arc<Runnable>>>>,
}

impl ExecutorInner {
    fn enqueue(&self, runnable: Arc<Runnable>) {
        if self.stopping.load(Ordering::Acquire) {
            runnable.cancel();
            return;
        }
        {
            let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
            if self.stopping.load(Ordering::Acquire) {
                drop(ready);
                runnable.cancel();
                return;
            }
            ready.push_back(runnable);
        }
        self.available.notify_one();
        #[cfg(target_arch = "wasm32")]
        self.wake_browser();
    }

    #[cfg(target_arch = "wasm32")]
    fn wake_browser(&self) {
        if self.sleeping.swap(false, Ordering::AcqRel) {
            crate::platform::portable::wake_after(0.);
        }
    }
}

struct Runnable {
    id: u64,
    future: Mutex<Option<BoxFuture<()>>>,
    scheduler: Weak<ExecutorInner>,
    status: AtomicU8,
    aborted: AtomicBool,
}

impl Runnable {
    fn new(id: u64, future: BoxFuture<()>, scheduler: Weak<ExecutorInner>) -> Arc<Self> {
        Arc::new(Self {
            id,
            future: Mutex::new(Some(future)),
            scheduler,
            status: AtomicU8::new(STATE_QUEUED),
            aborted: AtomicBool::new(false),
        })
    }

    fn is_complete(&self) -> bool {
        self.status.load(Ordering::Acquire) == STATE_COMPLETE
    }

    fn schedule(self: &Arc<Self>) {
        let mut current = self.status.load(Ordering::Acquire);
        loop {
            match current {
                STATE_IDLE => {
                    match self.status.compare_exchange_weak(
                        STATE_IDLE,
                        STATE_QUEUED,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) {
                        Ok(_) => {
                            if let Some(scheduler) = self.scheduler.upgrade() {
                                scheduler.enqueue(Arc::clone(self));
                            }
                            return;
                        }
                        Err(actual) => current = actual,
                    }
                }
                STATE_POLLING => {
                    match self.status.compare_exchange_weak(
                        STATE_POLLING,
                        STATE_POLLING_WOKEN,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) {
                        Ok(_) => return,
                        Err(actual) => current = actual,
                    }
                }
                // Already queued, already flagged for re-poll, or permanently complete.
                STATE_QUEUED | STATE_POLLING_WOKEN | STATE_COMPLETE => return,
                _ => return,
            }
        }
    }

    fn cancel(&self) {
        self.aborted.store(true, Ordering::SeqCst);

        let mut current = self.status.load(Ordering::SeqCst);
        loop {
            match current {
                STATE_IDLE => {
                    match self.status.compare_exchange_weak(
                        STATE_IDLE,
                        STATE_COMPLETE,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    ) {
                        Ok(_) => {
                            self.drop_future();
                            return;
                        }
                        Err(actual) => current = actual,
                    }
                }
                STATE_QUEUED => {
                    match self.status.compare_exchange_weak(
                        STATE_QUEUED,
                        STATE_COMPLETE,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    ) {
                        Ok(_) => {
                            self.drop_future();
                            return;
                        }
                        Err(actual) => current = actual,
                    }
                }
                // Polling thread owns the future on its stack and will observe `aborted` before
                // settling into `IDLE` or `QUEUED`.
                STATE_POLLING | STATE_POLLING_WOKEN | STATE_COMPLETE => return,
                _ => return,
            }
        }
    }

    fn drop_future(&self) {
        let taken = {
            let mut slot = self.future.lock().unwrap_or_else(PoisonError::into_inner);
            slot.take()
        };
        // Drop strictly outside `self.future` lock so Drop impls may safely wake or cancel.
        drop(taken);
    }

    fn poll(self: &Arc<Self>) {
        if self
            .status
            .compare_exchange(
                STATE_QUEUED,
                STATE_POLLING,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_err()
        {
            return;
        }

        if self.aborted.load(Ordering::SeqCst) {
            self.status.store(STATE_COMPLETE, Ordering::SeqCst);
            self.drop_future();
            return;
        }

        // Take exclusive ownership of the future out of the mutex so zero locks are held during poll.
        let mut future = {
            let mut slot = self.future.lock().unwrap_or_else(PoisonError::into_inner);
            match slot.take() {
                Some(fut) => fut,
                None => {
                    self.status.store(STATE_COMPLETE, Ordering::SeqCst);
                    return;
                }
            }
        };

        let waker = Waker::from(Arc::clone(self));
        let mut cx = Context::from_waker(&waker);

        let poll_outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            future.as_mut().poll(&mut cx)
        }));

        match poll_outcome {
            Ok(Poll::Ready(())) | Err(_) => {
                self.status.store(STATE_COMPLETE, Ordering::SeqCst);
                // Drop `future` outside all locks.
                drop(future);
            }
            Ok(Poll::Pending) => {
                if self.aborted.load(Ordering::SeqCst) {
                    self.status.store(STATE_COMPLETE, Ordering::SeqCst);
                    drop(future);
                    return;
                }

                // Store the future back before exposing `IDLE` or `QUEUED` so a concurrent
                // `cancel()` winning `IDLE/QUEUED -> COMPLETE` always finds and drops it.
                {
                    let mut slot = self.future.lock().unwrap_or_else(PoisonError::into_inner);
                    *slot = Some(future);
                }

                match self.status.compare_exchange(
                    STATE_POLLING,
                    STATE_IDLE,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                ) {
                    Ok(_) => {
                        // Dekker check: if `cancel()` ran concurrently before `POLLING -> IDLE`,
                        // we are guaranteed to see `aborted == true` here.
                        if self.aborted.load(Ordering::SeqCst)
                            && self
                                .status
                                .compare_exchange(
                                    STATE_IDLE,
                                    STATE_COMPLETE,
                                    Ordering::SeqCst,
                                    Ordering::SeqCst,
                                )
                                .is_ok()
                        {
                            self.drop_future();
                        }
                    }
                    Err(STATE_POLLING_WOKEN) => {
                        // Woken during poll: transition to QUEUED unless aborted.
                        if self.aborted.load(Ordering::SeqCst) {
                            self.status.store(STATE_COMPLETE, Ordering::SeqCst);
                            self.drop_future();
                            return;
                        }
                        if self
                            .status
                            .compare_exchange(
                                STATE_POLLING_WOKEN,
                                STATE_QUEUED,
                                Ordering::SeqCst,
                                Ordering::SeqCst,
                            )
                            .is_ok()
                        {
                            if self.aborted.load(Ordering::SeqCst) {
                                if self
                                    .status
                                    .compare_exchange(
                                        STATE_QUEUED,
                                        STATE_COMPLETE,
                                        Ordering::SeqCst,
                                        Ordering::SeqCst,
                                    )
                                    .is_ok()
                                {
                                    self.drop_future();
                                }
                                return;
                            }
                            if let Some(scheduler) = self.scheduler.upgrade() {
                                scheduler.enqueue(Arc::clone(self));
                            } else {
                                self.cancel();
                            }
                        }
                    }
                    Err(_) => {
                        // Unexpected state; clean up safely.
                        self.cancel();
                    }
                }
            }
        }
    }
}

impl Wake for Runnable {
    fn wake(self: Arc<Self>) {
        self.schedule();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.schedule();
    }
}

/// Handle to a spawned future on an [`Executor`], allowing status inspection and cancellation.
#[derive(Clone)]
pub struct TaskHandle {
    runnable: Weak<Runnable>,
    abort: AbortHandle,
}

impl fmt::Debug for TaskHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskHandle")
            .field("aborted", &self.is_aborted())
            .field("complete", &self.is_complete())
            .finish()
    }
}

impl TaskHandle {
    /// Cancels the spawned future, dropping it promptly if pending.
    pub fn abort(&self) {
        self.abort.abort();
        if let Some(runnable) = self.runnable.upgrade() {
            runnable.cancel();
        }
    }

    /// Returns `true` if cancellation was requested for this task.
    #[must_use]
    pub fn is_aborted(&self) -> bool {
        self.abort.is_aborted()
    }

    /// Returns `true` if the task has completed or been cancelled.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        match self.runnable.upgrade() {
            Some(runnable) => runnable.is_complete(),
            None => true,
        }
    }
}

/// Multi-threaded wake-driven async executor built exclusively on Rust `std`.
///
/// [`Executor::manual`] builds a thread-free variant stepped by hand for deterministic tests.
/// On wasm32 every executor is stepped cooperatively and has zero worker threads.
pub struct Executor {
    inner: Arc<ExecutorInner>,
    workers: Mutex<Vec<JoinHandle<()>>>,
    worker_count: usize,
}

impl Default for Executor {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Executor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Executor")
            .field("worker_count", &self.worker_count)
            .finish()
    }
}

impl Executor {
    /// Creates an [`Executor`] sized to the host's available parallelism (clamped to `2..=4`).
    #[must_use]
    pub fn new() -> Self {
        let default_workers = thread::available_parallelism()
            .map(|n| n.get().clamp(2, 4))
            .unwrap_or(2);
        Self::with_workers(default_workers)
    }

    /// Creates an [`Executor`] with an explicit number of worker threads (clamped to at least 1).
    #[must_use]
    pub fn with_workers(worker_count: usize) -> Self {
        let count = if cfg!(target_arch = "wasm32") {
            0
        } else {
            worker_count.max(1)
        };
        let inner = Arc::new(ExecutorInner {
            #[cfg(target_arch = "wasm32")]
            sleeping: AtomicBool::new(false),
            ready: Mutex::new(VecDeque::new()),
            available: Condvar::new(),
            stopping: AtomicBool::new(false),
            next_id: AtomicU64::new(0),
            registry: None,
        });

        let mut handles = Vec::with_capacity(count);
        for index in 0..count {
            let shared = Arc::clone(&inner);
            let builder = thread::Builder::new().name(format!("rusty-gui-exec-{index}"));
            let spawned = builder.spawn(move || executor_worker_loop(&shared));
            if let Ok(handle) = spawned {
                handles.push(handle);
            } else {
                let shared_fallback = Arc::clone(&inner);
                handles.push(thread::spawn(move || {
                    executor_worker_loop(&shared_fallback)
                }));
            }
        }

        Self {
            inner,
            workers: Mutex::new(handles),
            worker_count: count,
        }
    }

    /// Creates a thread-free executor whose ready tasks run only when the owner calls
    /// [`Self::run_ready`]. Used by the deterministic test scheduler to pick the next task
    /// from a seeded random generator instead of the operating system.
    #[must_use]
    pub fn manual() -> Self {
        let inner = Arc::new(ExecutorInner {
            #[cfg(target_arch = "wasm32")]
            sleeping: AtomicBool::new(false),
            ready: Mutex::new(VecDeque::new()),
            available: Condvar::new(),
            stopping: AtomicBool::new(false),
            next_id: AtomicU64::new(0),
            registry: Some(Mutex::new(Vec::new())),
        });
        Self {
            inner,
            workers: Mutex::new(Vec::new()),
            worker_count: 0,
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn set_sleeping(&self, sleeping: bool) {
        self.inner.sleeping.store(sleeping, Ordering::Release);
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn has_queued_tasks(&self) -> bool {
        !self
            .inner
            .ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn wake_browser(&self) {
        self.inner.wake_browser();
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn browser_waker(&self) -> impl Fn() + Send + Sync + 'static {
        let weak = Arc::downgrade(&self.inner);
        move || {
            if let Some(inner) = weak.upgrade() {
                inner.wake_browser();
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn poll_once(&self) -> bool {
        let task = self
            .inner
            .ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let Some(task) = task else { return false };
        task.poll();
        true
    }

    /// Whether this executor is manually stepped (see [`Self::manual`]).
    #[must_use]
    pub fn is_manual(&self) -> bool {
        self.worker_count == 0
    }

    /// Number of tasks currently queued to run. Cancelled tasks are discarded first.
    #[must_use]
    pub fn ready_len(&self) -> usize {
        let mut ready = self
            .inner
            .ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        ready.retain(|r| !r.is_complete());
        ready.len()
    }

    /// Polls the queued task at `index` (in queue order) once and returns its stable id.
    ///
    /// Returns `None` when `index` is out of range. Task ids count up from zero in spawn order.
    pub fn run_ready(&self, index: usize) -> Option<u64> {
        let runnable = {
            let mut ready = self
                .inner
                .ready
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            ready.retain(|r| !r.is_complete());
            ready.remove(index)?
        };
        let id = runnable.id;
        runnable.poll();
        Some(id)
    }

    /// Number of spawned tasks that have neither completed nor been cancelled.
    ///
    /// Only tracked by [`Self::manual`] executors; others report zero.
    #[must_use]
    pub fn live_tasks(&self) -> usize {
        let Some(registry) = &self.inner.registry else {
            return 0;
        };
        let mut tasks = registry.lock().unwrap_or_else(PoisonError::into_inner);
        tasks.retain(|r| !r.is_complete());
        tasks.len()
    }

    /// Returns the number of worker threads driving this executor.
    #[must_use]
    pub fn worker_count(&self) -> usize {
        self.worker_count
    }

    /// Spawns a `Send + 'static` future onto the executor and returns a [`TaskHandle`].
    pub fn spawn<F>(&self, future: F) -> TaskHandle
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.spawn_abortable(future, AbortHandle::new())
    }

    /// Spawns a future bound to an external [`AbortHandle`].
    ///
    /// Calling `abort.abort()` drops the future promptly if it is pending or queued.
    pub fn spawn_abortable<F>(&self, future: F, abort: AbortHandle) -> TaskHandle
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.spawn_boxed(
            Box::pin(future),
            std::slice::from_ref(&abort),
            abort.clone(),
        )
    }

    pub(crate) fn spawn_with_aborts(
        &self,
        future: BoxFuture<()>,
        aborts: &[AbortHandle],
    ) -> TaskHandle {
        let primary = aborts.first().cloned().unwrap_or_else(AbortHandle::new);
        self.spawn_boxed(future, aborts, primary)
    }

    fn spawn_boxed(
        &self,
        future: BoxFuture<()>,
        aborts: &[AbortHandle],
        primary_abort: AbortHandle,
    ) -> TaskHandle {
        if self.inner.stopping.load(Ordering::Acquire) || aborts.iter().any(AbortHandle::is_aborted)
        {
            drop(future);
            return TaskHandle {
                runnable: Weak::new(),
                abort: primary_abort,
            };
        }

        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let runnable = Runnable::new(id, future, Arc::downgrade(&self.inner));
        let weak_runnable = Arc::downgrade(&runnable);
        if let Some(registry) = &self.inner.registry {
            registry
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Arc::clone(&runnable));
        }

        for handle in aborts {
            let weak_for_hook = Weak::clone(&weak_runnable);
            handle.on_abort(move || {
                if let Some(target) = weak_for_hook.upgrade() {
                    target.cancel();
                }
            });
        }

        if !aborts.iter().any(AbortHandle::is_aborted) {
            self.inner.enqueue(runnable);
        } else {
            runnable.cancel();
        }

        TaskHandle {
            runnable: weak_runnable,
            abort: primary_abort,
        }
    }

    /// Signals all workers to stop, cancels queued tasks, and joins the other workers.
    pub fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        let queued = {
            let mut ready = self
                .inner
                .ready
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *ready)
        };
        for runnable in queued {
            runnable.cancel();
        }
        self.inner.available.notify_all();
        if let Some(registry) = &self.inner.registry {
            let all = std::mem::take(&mut *registry.lock().unwrap_or_else(PoisonError::into_inner));
            for runnable in all {
                runnable.cancel();
            }
        }

        let handles = {
            let mut guard = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        for handle in handles {
            super::join_other_thread(handle);
        }
    }
}

impl Drop for Executor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn executor_worker_loop(inner: &ExecutorInner) {
    loop {
        let runnable = {
            let mut ready = inner.ready.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if inner.stopping.load(Ordering::Acquire) {
                    return;
                }
                if let Some(next) = ready.pop_front() {
                    break next;
                }
                ready = inner
                    .available
                    .wait(ready)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };

        runnable.poll();
    }
}
