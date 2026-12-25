//! Moves a file in parts between this program and somewhere else, such as a server.
use super::{FileError, PickedFile, SaveFile, lock, pause};
use crate::runtime::Instant;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// Why a part did not arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartError {
    /// The connection is away. The part is asked for again until
    /// [`TransferOptions::patience`] ends.
    Lost(String),
    /// It would fail again.
    Failed(String),
}
impl From<FileError> for PartError {
    fn from(e: FileError) -> Self {
        Self::Failed(e.to_string())
    }
}

/// How a [`Transfer`] moves its parts.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TransferOptions {
    /// Bytes of a part.
    pub part: usize,
    /// Parts under way at the same time.
    pub at_once: usize,
    /// How long a lost connection is waited for.
    pub patience: Duration,
    /// The first part goes alone, so that its answer can say which state of the file the other
    /// parts belong to.
    pub first_alone: bool,
}
impl Default for TransferOptions {
    fn default() -> Self {
        Self {
            part: 1 << 20,
            at_once: 4,
            patience: Duration::from_secs(90),
            first_alone: false,
        }
    }
}
impl TransferOptions {
    /// Sets the bytes of a part.
    #[must_use]
    pub fn with_part(mut self, part: usize) -> Self {
        self.part = part.max(1);
        self
    }
    /// Sets how many parts are under way at the same time.
    #[must_use]
    pub fn with_at_once(mut self, at_once: usize) -> Self {
        self.at_once = at_once.max(1);
        self
    }
    /// Sets how long a lost connection is waited for.
    #[must_use]
    pub fn with_patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }
    /// Sends the first part alone.
    #[must_use]
    pub fn with_first_alone(mut self, alone: bool) -> Self {
        self.first_alone = alone;
        self
    }
}

/// How far a [`Transfer`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    /// Bytes that arrived.
    pub done: u64,
    /// Bytes of the whole file.
    pub total: u64,
    /// The connection is away and is being waited for.
    pub waiting: bool,
}
impl Progress {
    /// From 0 to 1. An empty file is complete.
    #[must_use]
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            return 1.;
        }
        (self.done as f64 / self.total as f64).clamp(0., 1.) as f32
    }
}

#[derive(Default)]
struct State {
    done: AtomicU64,
    total: AtomicU64,
    lost: AtomicU64,
    stopped: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

/// Follows and stops one file on its way. Keep a clone beside the task that moves it.
///
/// ```no_run
/// use rusty_gui::files::{FileError, PartError, SaveFile, Transfer, TransferOptions};
/// # async fn ask(at: u64, len: usize) -> Result<Vec<u8>, PartError> { Ok(vec![0; len]) }
/// async fn download(transfer: Transfer, size: u64) -> Result<(), FileError> {
///     let to = SaveFile::in_downloads("survey.csv", Some(size)).await?;
///     let options = TransferOptions::default();
///     // `ask` gets one part from your server, by any road.
///     transfer.receive(&to, size, options, ask).await?;
///     to.finish().await?;
///     Ok(())
/// }
/// ```
#[derive(Clone, Default)]
pub struct Transfer(Arc<State>);
impl std::fmt::Debug for Transfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Transfer").field(&self.progress()).finish()
    }
}

impl Transfer {
    /// One that has not begun.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// How far it is.
    #[must_use]
    pub fn progress(&self) -> Progress {
        Progress {
            done: self.0.done.load(Ordering::Acquire),
            total: self.0.total.load(Ordering::Acquire),
            waiting: self.0.lost.load(Ordering::Acquire) > 0,
        }
    }
    /// Ends it. [`Self::ask`], [`Self::receive`] and [`Self::send`] then answer [`FileError::Stopped`].
    pub fn cancel(&self) {
        self.0.stopped.store(true, Ordering::Release);
        if let Some(waker) = lock(&self.0.waker).take() {
            waker.wake();
        }
    }
    /// Whether [`Self::cancel`] was called.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.stopped.load(Ordering::Acquire)
    }
    fn begin(&self, total: u64) {
        self.0.total.store(total, Ordering::Release);
        self.0.done.store(0, Ordering::Release);
    }

    /// Asks for something it needs before the parts, such as the size of the file, with the same
    /// patience, and shown as [`Progress::waiting`] in the same way.
    ///
    /// ```no_run
    /// use rusty_gui::files::{FileError, PartError, SaveFile, Transfer, TransferOptions};
    /// # async fn size() -> Result<u64, PartError> { Ok(0) }
    /// # async fn part(at: u64, len: usize) -> Result<Vec<u8>, PartError> { Ok(vec![0; len]) }
    /// async fn download(transfer: Transfer) -> Result<(), FileError> {
    ///     let options = TransferOptions::default();
    ///     let size = transfer.ask(options.patience, size).await?;
    ///     let to = SaveFile::in_downloads("survey.csv", Some(size)).await?;
    ///     transfer.receive(&to, size, options, part).await?;
    ///     to.finish().await?;
    ///     Ok(())
    /// }
    /// ```
    ///
    /// # Errors
    /// The first [`PartError`] that does not go away, or [`FileError::Stopped`].
    pub async fn ask<T, F, P>(&self, patience: Duration, question: F) -> Result<T, FileError>
    where
        F: Fn() -> P,
        P: Future<Output = Result<T, PartError>>,
    {
        self.unless_stopped(self.kept(patience, question)).await
    }

    /// Fills `to` with `size` bytes. `fetch(offset, len)` gets one part. Finish `to` afterwards.
    ///
    /// # Errors
    /// The first [`PartError`] that does not go away, a failed write, or [`FileError::Stopped`].
    pub async fn receive<F, P>(
        &self,
        to: &SaveFile,
        size: u64,
        options: TransferOptions,
        fetch: F,
    ) -> Result<(), FileError>
    where
        F: Fn(u64, usize) -> P,
        P: Future<Output = Result<Vec<u8>, PartError>>,
    {
        self.begin(size);
        let part = options.part.max(1) as u64;
        let one = |at: u64| {
            let (fetch, to) = (&fetch, to);
            async move {
                let len = part.min(size - at) as usize;
                let bytes = self.kept(options.patience, || fetch(at, len)).await?;
                if bytes.len() != len {
                    return Err(FileError::Failed("The file changed. Start again.".into()));
                }
                to.write(at, bytes).await?;
                self.0.done.fetch_add(len as u64, Ordering::AcqRel);
                Ok(())
            }
        };
        let mut offsets = (0..size.div_ceil(part)).map(|n| n * part);
        let work = async {
            if options.first_alone {
                if let Some(at) = offsets.next() {
                    one(at).await?;
                }
            }
            Together::new(options.at_once, offsets.map(one)).await
        };
        self.unless_stopped(work).await
    }

    /// Reads `from` and hands it over. `put(offset, bytes)` takes one part and says how much of the
    /// file the other side has from its beginning. Parts of one round go at the same time. After a
    /// loss it goes on from what the other side has.
    ///
    /// # Errors
    /// As [`Self::receive`].
    pub async fn send<F, P>(
        &self,
        from: &PickedFile,
        options: TransferOptions,
        put: F,
    ) -> Result<(), FileError>
    where
        F: Fn(u64, Vec<u8>) -> P,
        P: Future<Output = Result<u64, PartError>>,
    {
        let size = from.size();
        self.begin(size);
        let part = options.part.max(1) as u64;
        let work = async {
            let has = AtomicU64::new(0);
            while has.load(Ordering::Acquire) < size {
                let before = has.load(Ordering::Acquire);
                self.kept(options.patience, || async {
                    let start = has.load(Ordering::Acquire);
                    let round = (0..options.at_once.max(1) as u64)
                        .map(|n| start + n * part)
                        .take_while(|at| *at < size);
                    // All are read before the first goes, or a slow one would come out of order.
                    let mut parts = Vec::new();
                    for at in round {
                        parts.push((at, from.read(at, part as usize).await?));
                    }
                    let lost = Mutex::new(None);
                    let sent = parts.into_iter().map(|(at, bytes)| {
                        let (put, has, lost) = (&put, &has, &lost);
                        async move {
                            match put(at, bytes).await {
                                Ok(received) => {
                                    has.fetch_max(received.min(size), Ordering::AcqRel);
                                }
                                Err(why) => drop(lock(lost).get_or_insert(why)),
                            }
                            Ok(())
                        }
                    });
                    let all: Result<(), FileError> = Together::new(usize::MAX, sent).await;
                    all?;
                    self.0
                        .done
                        .store(has.load(Ordering::Acquire), Ordering::Release);
                    let lost = lock(&lost).take();
                    lost.map_or(Ok(()), Err)
                })
                .await?;
                if has.load(Ordering::Acquire) <= before {
                    return Err(FileError::Failed(
                        "The other side did not take the file".into(),
                    ));
                }
            }
            Ok(())
        };
        self.unless_stopped(work).await
    }

    /// Asks again while the connection is away, and says so.
    async fn kept<T, P>(&self, patience: Duration, ask: impl Fn() -> P) -> Result<T, FileError>
    where
        P: Future<Output = Result<T, PartError>>,
    {
        let mut lost: Option<(Instant, Away<'_>)> = None;
        let mut wait = Duration::from_millis(500);
        loop {
            match ask().await {
                Ok(value) => return Ok(value),
                Err(PartError::Failed(why)) => return Err(FileError::Failed(why)),
                Err(PartError::Lost(why)) => {
                    let (since, _) =
                        lost.get_or_insert_with(|| (Instant::now(), Away::new(&self.0)));
                    if Instant::now().duration_since(*since) + wait > patience {
                        return Err(FileError::Failed(why));
                    }
                    pause(wait).await?;
                    wait = (wait * 2).min(Duration::from_secs(8));
                }
            }
        }
    }

    /// Runs `work` until [`Self::cancel`].
    fn unless_stopped<'a, T, W>(&'a self, work: W) -> UnlessStopped<'a, W>
    where
        W: Future<Output = Result<T, FileError>>,
    {
        UnlessStopped {
            state: &self.0,
            work: Box::pin(work),
        }
    }
}

/// Counts as waiting for as long as it lives.
struct Away<'a>(&'a State);
impl<'a> Away<'a> {
    fn new(state: &'a State) -> Self {
        state.lost.fetch_add(1, Ordering::AcqRel);
        Self(state)
    }
}
impl Drop for Away<'_> {
    fn drop(&mut self) {
        self.0.lost.fetch_sub(1, Ordering::AcqRel);
    }
}

struct UnlessStopped<'a, W> {
    state: &'a State,
    work: Pin<Box<W>>,
}
impl<T, W: Future<Output = Result<T, FileError>>> Future for UnlessStopped<'_, W> {
    type Output = Result<T, FileError>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        *lock(&self.state.waker) = Some(cx.waker().clone());
        if self.state.stopped.load(Ordering::Acquire) {
            return Poll::Ready(Err(FileError::Stopped));
        }
        self.work.as_mut().poll(cx)
    }
}

/// Runs futures side by side, a few at a time, up to the first error.
struct Together<I, F> {
    most: usize,
    rest: I,
    under_way: Vec<Pin<Box<F>>>,
}
impl<I: Iterator<Item = F>, F> Together<I, F> {
    fn new(most: usize, rest: I) -> Self {
        Self {
            most: most.max(1),
            rest,
            under_way: Vec::new(),
        }
    }
}
// Nothing in it is pinned in place: the futures are in boxes.
impl<I, F> Unpin for Together<I, F> {}
impl<I: Iterator<Item = F>, F: Future<Output = Result<(), FileError>>> Future for Together<I, F> {
    type Output = Result<(), FileError>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = &mut *self;
        loop {
            while this.under_way.len() < this.most {
                let Some(next) = this.rest.next() else { break };
                this.under_way.push(Box::pin(next));
            }
            let mut ended = false;
            let mut n = 0;
            while let Some(one) = this.under_way.get_mut(n) {
                match one.as_mut().poll(cx) {
                    Poll::Pending => n += 1,
                    Poll::Ready(Err(why)) => return Poll::Ready(Err(why)),
                    Poll::Ready(Ok(())) => {
                        drop(this.under_way.swap_remove(n));
                        ended = true;
                    }
                }
            }
            if this.under_way.is_empty() && !ended {
                return Poll::Ready(Ok(()));
            }
            if !ended {
                return Poll::Pending;
            }
        }
    }
}
