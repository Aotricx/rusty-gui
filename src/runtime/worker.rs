//! Bounded blocking worker pool isolating synchronous I/O and CPU-heavy work from async futures.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::runtime::Instant;
use crate::runtime::task::AbortHandle;

/// How long shutdown waits for blocking jobs before detaching their threads.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(250);

type BlockingJob = Box<dyn FnOnce() + Send + 'static>;

struct PoolInner {
    queue: Mutex<VecDeque<(u64, BlockingJob)>>,
    next_id: AtomicU64,
    available: Condvar,
    stopping: AtomicBool,
    active: AtomicUsize,
}

/// Bounded thread pool for executing [`crate::runtime::Task::blocking`] closures off the UI and
/// async executor threads.
///
/// Worker threads park on a condition variable when idle (zero CPU usage) and join cleanly on
/// [`Drop`].
pub struct BlockingPool {
    inner: Arc<PoolInner>,
    workers: Mutex<Vec<JoinHandle<()>>>,
    worker_count: usize,
}

impl fmt::Debug for BlockingPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockingPool")
            .field("worker_count", &self.worker_count)
            .field("active", &self.active_count())
            .field("pending", &self.pending_count())
            .finish()
    }
}

impl BlockingPool {
    /// Creates a new bounded [`BlockingPool`] with `worker_count` OS threads (clamped to at least 1).
    /// On WebAssembly, jobs run cooperatively via [Self::run_pending].
    #[must_use]
    pub fn new(worker_count: usize) -> Self {
        if cfg!(target_arch = "wasm32") {
            return Self::manual();
        }
        let count = worker_count.max(1);
        let inner = Self::new_inner();

        let mut handles = Vec::with_capacity(count);
        for index in 0..count {
            let shared = Arc::clone(&inner);
            let builder = thread::Builder::new().name(format!("rusty-gui-blocking-{index}"));
            let spawned = builder.spawn(move || worker_loop(&shared));
            if let Ok(handle) = spawned {
                handles.push(handle);
            } else {
                // Fallback without custom thread name if OS rejects naming.
                let shared_fallback = Arc::clone(&inner);
                handles.push(thread::spawn(move || worker_loop(&shared_fallback)));
            }
        }

        Self {
            inner,
            workers: Mutex::new(handles),
            worker_count: count,
        }
    }

    fn new_inner() -> Arc<PoolInner> {
        Arc::new(PoolInner {
            queue: Mutex::new(VecDeque::new()),
            next_id: AtomicU64::new(0),
            available: Condvar::new(),
            stopping: AtomicBool::new(false),
            active: AtomicUsize::new(0),
        })
    }

    /// Creates a thread-free pool whose queued jobs run only when the owner calls
    /// [`Self::run_pending`]. Used by the deterministic test scheduler.
    #[must_use]
    pub fn manual() -> Self {
        Self {
            inner: Self::new_inner(),
            workers: Mutex::new(Vec::new()),
            worker_count: 0,
        }
    }

    /// Runs the queued job at `index` on the calling thread and returns its stable id.
    ///
    /// Returns `None` when `index` is out of range. Ids count up from zero in submission order.
    pub fn run_pending(&self, index: usize) -> Option<u64> {
        let (id, job) = {
            let mut queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            queue.remove(index)?
        };
        self.inner.active.fetch_add(1, Ordering::AcqRel);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        self.inner.active.fetch_sub(1, Ordering::AcqRel);
        Some(id)
    }

    /// Returns the fixed number of worker threads in this pool.
    #[must_use]
    pub fn worker_count(&self) -> usize {
        self.worker_count
    }

    /// Returns the number of blocking jobs currently executing.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.inner.active.load(Ordering::Acquire)
    }

    /// Returns the number of blocking jobs queued and waiting for a worker thread.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.inner
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Submits a blocking closure to run on the worker pool.
    ///
    /// If the pool has already begun shutting down, the closure is dropped without running.
    pub fn spawn(&self, work: impl FnOnce() + Send + 'static) {
        if self.inner.stopping.load(Ordering::Acquire) {
            return;
        }
        {
            let mut queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.inner.stopping.load(Ordering::Acquire) {
                return;
            }
            let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
            queue.push_back((id, Box::new(work)));
        }
        self.inner.available.notify_one();
    }

    /// Submits a blocking closure guarded by `aborts`; if any handle is aborted before execution
    /// starts, the closure is skipped.
    pub fn spawn_abortable(&self, aborts: Vec<AbortHandle>, work: impl FnOnce() + Send + 'static) {
        if aborts.iter().any(AbortHandle::is_aborted) {
            return;
        }
        self.spawn(move || {
            if aborts.iter().any(AbortHandle::is_aborted) {
                return;
            }
            work();
        });
    }

    /// Stops accepting new jobs and drops unstarted queued jobs. Waits briefly for the workers
    /// to finish, then detaches any still inside a job, such as blocked network or file I/O,
    /// so closing the app never hangs on it.
    pub fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        {
            let mut queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            queue.clear();
        }
        self.inner.available.notify_all();

        let handles = {
            let mut guard = self.workers.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        let caller = thread::current().id();
        let busy = |h: &JoinHandle<()>| !h.is_finished() && h.thread().id() != caller;
        if handles.iter().any(busy) {
            let deadline = Instant::now().checked_add(SHUTDOWN_WAIT);
            while handles.iter().any(busy) && deadline.is_some_and(|at| Instant::now() < at) {
                thread::sleep(Duration::from_millis(1));
            }
        }
        for handle in handles {
            // Dropping an unfinished handle detaches its thread.
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for BlockingPool {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker_loop(inner: &PoolInner) {
    loop {
        let job = {
            let mut queue = inner.queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if inner.stopping.load(Ordering::Acquire) {
                    return;
                }
                if let Some((_, next)) = queue.pop_front() {
                    break next;
                }
                queue = inner
                    .available
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };

        inner.active.fetch_add(1, Ordering::AcqRel);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        inner.active.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn shutdown_detaches_a_job_that_will_not_finish() {
        let pool = BlockingPool::new(1);
        let (started, running) = mpsc::channel();
        let (release, blocked) = mpsc::channel::<()>();
        pool.spawn(move || {
            let _ = started.send(());
            let _ = blocked.recv_timeout(Duration::from_secs(60));
        });
        assert!(running.recv_timeout(Duration::from_secs(5)).is_ok());
        let began = Instant::now();
        drop(pool);
        assert!(Instant::now().saturating_duration_since(began) < Duration::from_secs(5));
        let _ = release.send(());
    }
}
