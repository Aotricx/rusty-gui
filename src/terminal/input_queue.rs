//! Input a PTY child has not taken yet: a bounded queue drained by one writer thread, so the
//! thread that types or pastes never waits for the child.
use std::collections::VecDeque;
use std::io;
use std::sync::{Condvar, Mutex, MutexGuard};

/// Once this many accepted bytes wait to be written, nothing more is accepted. One write may
/// pass it, so a paste of any size is taken whole; the queue then holds at most that write more.
pub(super) const MAX_PENDING_INPUT: usize = 8 << 20;
/// Bytes handed to one write.
const CHUNK: usize = 4096;

/// The queue between [`InputQueue::push`] and the thread in [`InputQueue::drain`].
#[derive(Default)]
pub(super) struct InputQueue {
    pending: Mutex<Pending>,
    queued: Condvar,
}

#[derive(Default)]
struct Pending {
    /// Bytes not yet written, including those of the write in progress.
    bytes: VecDeque<u8>,
    /// Stopped, or writing failed; nothing more is accepted.
    closed: bool,
}

impl InputQueue {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn close(pending: &mut Pending) {
        pending.closed = true;
        pending.bytes = VecDeque::new();
    }

    /// Accepts all of `bytes`, in order behind what is already queued, or none of them.
    ///
    /// `direct` writes without blocking and is only tried while nothing is queued. A
    /// transport that can only write by blocking returns `WouldBlock` from it.
    ///
    /// # Errors
    /// `WouldBlock` while [`MAX_PENDING_INPUT`] bytes or more are waiting, `BrokenPipe` once
    /// closed, otherwise whatever `direct` reports.
    pub(super) fn push(
        &self,
        mut bytes: &[u8],
        mut direct: impl FnMut(&[u8]) -> io::Result<usize>,
    ) -> io::Result<()> {
        let mut pending = self.lock();
        if pending.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if pending.bytes.len() >= MAX_PENDING_INPUT {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "terminal input queue is full",
            ));
        }
        while pending.bytes.is_empty() && !bytes.is_empty() {
            match direct(bytes) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n.min(bytes.len())..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        if !bytes.is_empty() {
            pending.bytes.extend(bytes);
            self.queued.notify_one();
        }
        Ok(())
    }

    /// The writer thread's body: passes queued input to `write` until [`Self::stop`] or a
    /// write error. `write` runs without the lock, so it may block without stalling
    /// [`Self::push`]; it returns `WouldBlock` or `Interrupted` to be called again.
    pub(super) fn drain(&self, mut write: impl FnMut(&[u8]) -> io::Result<usize>) {
        let mut chunk = Vec::with_capacity(CHUNK);
        loop {
            let mut pending = self.lock();
            while pending.bytes.is_empty() && !pending.closed {
                pending = self.queued.wait(pending).unwrap_or_else(|p| p.into_inner());
            }
            if pending.closed {
                return;
            }
            chunk.clear();
            chunk.extend(pending.bytes.iter().take(CHUNK));
            drop(pending);
            let written = write(&chunk);
            let mut pending = self.lock();
            match written {
                Ok(n) if n > 0 => {
                    let n = n.min(pending.bytes.len());
                    pending.bytes.drain(..n);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                _ => return Self::close(&mut pending),
            }
        }
    }

    /// Discards what is queued and ends [`Self::drain`]. A write already in progress is the
    /// transport's to interrupt.
    pub(super) fn stop(&self) {
        Self::close(&mut self.lock());
        self.queued.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn busy(_: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::WouldBlock.into())
    }

    fn kind(result: io::Result<()>) -> Option<io::ErrorKind> {
        result.err().map(|e| e.kind())
    }

    #[test]
    fn a_large_paste_is_taken_whole_and_then_nothing_more_until_the_child_reads() {
        let queue = InputQueue::default();
        // A key press the child has not read yet must not cost the person their paste.
        assert!(queue.push(b"k", busy).is_ok());
        let paste = vec![0; MAX_PENDING_INPUT * 2];
        assert!(queue.push(&paste, busy).is_ok());
        let queued = paste.len() + 1;
        assert_eq!(queue.lock().bytes.len(), queued);
        // Refused whole: nothing of it is queued.
        assert_eq!(
            kind(queue.push(b"ab", busy)),
            Some(io::ErrorKind::WouldBlock)
        );
        assert_eq!(queue.lock().bytes.len(), queued);
        // The child catches up, and input is accepted again.
        queue.lock().bytes.truncate(MAX_PENDING_INPUT - 1);
        assert!(queue.push(b"ab", busy).is_ok());
        assert_eq!(
            kind(queue.push(b"c", busy)),
            Some(io::ErrorKind::WouldBlock)
        );
    }

    #[test]
    fn bytes_leave_in_the_order_they_were_pushed() {
        let queue = InputQueue::default();
        let mut out = Vec::new();
        // The terminal takes two bytes, then no more.
        let mut room = 2;
        let pushed = queue.push(b"abcd", |bytes| {
            if room == 0 {
                return busy(bytes);
            }
            out.extend_from_slice(&bytes[..room]);
            Ok(std::mem::take(&mut room))
        });
        assert!(pushed.is_ok());
        let later = queue.push(b"ef", |_| {
            Err(io::Error::other("must not pass the queued bytes"))
        });
        assert!(later.is_ok());
        let long = vec![b'x'; 3 * CHUNK];
        assert!(queue.push(&long, busy).is_ok());
        queue.drain(|chunk| {
            // Short writes must not skip or repeat anything.
            let n = chunk.len().min(1000);
            out.extend_from_slice(&chunk[..n]);
            if out.len() == 6 + long.len() {
                queue.stop();
            }
            Ok(n)
        });
        assert_eq!(&out[..6], b"abcdef");
        assert_eq!(&out[6..], long);
    }

    #[test]
    fn stopping_ends_a_waiting_and_a_blocked_writer() {
        for blocked in [false, true] {
            let queue = Arc::new(InputQueue::default());
            let (started, entered) = mpsc::channel();
            let (release, blocking) = mpsc::channel::<()>();
            let (done, finished) = mpsc::channel();
            let writer = queue.clone();
            let thread = thread::spawn(move || {
                writer.drain(|_| {
                    let _ = started.send(());
                    // Returns once the other end is closed, as a broken pipe does.
                    let _ = blocking.recv();
                    Err(io::ErrorKind::BrokenPipe.into())
                });
                let _ = done.send(());
            });
            if blocked {
                assert!(queue.push(b"first", busy).is_ok());
                assert!(entered.recv_timeout(Duration::from_secs(5)).is_ok());
                // The writer is stuck in its write; pushing still returns.
                assert!(queue.push(b"second", busy).is_ok());
            }
            queue.stop();
            drop(release);
            assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok());
            assert!(thread.join().is_ok());
            assert_eq!(
                kind(queue.push(b"x", busy)),
                Some(io::ErrorKind::BrokenPipe)
            );
        }
    }

    #[test]
    fn a_failed_write_closes_the_queue() {
        let queue = InputQueue::default();
        assert!(queue.push(b"abc", busy).is_ok());
        queue.drain(|_| Err(io::ErrorKind::BrokenPipe.into()));
        assert_eq!(
            kind(queue.push(b"x", busy)),
            Some(io::ErrorKind::BrokenPipe)
        );
    }
}
