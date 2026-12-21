//! A reader thread for backends whose read call blocks until a chunk is ready.
#![cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]

use super::{MicError, PcmSink};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long stopping waits for a read in progress before leaving the thread to finish alone.
const STOP_WAIT: Duration = Duration::from_millis(500);

/// A device opened on the reader thread whose `read` fills a whole buffer (blocking).
pub(super) trait Reader {
    /// Blocks until `out` is full.
    fn read(&mut self, out: &mut [i16]) -> Result<(), MicError>;
}

/// The running thread; stopping joins it, so the device is closed when `stop` returns unless
/// its read is stalled or `stop` runs on the thread itself.
pub(super) struct ReaderThread {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ReaderThread {
    /// Opens the device on the new thread (so it need not be `Send`) and returns its open
    /// error, or the running thread.
    pub(super) fn spawn<R: Reader + 'static>(
        open: impl FnOnce() -> Result<R, MicError> + Send + 'static,
        frames: usize,
        sink: Arc<dyn PcmSink>,
    ) -> Result<Self, MicError> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (ready, opened) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("rusty-gui-mic".into())
            .spawn(move || {
                let mut reader = match open() {
                    Ok(reader) => {
                        let _ = ready.send(Ok(()));
                        reader
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let mut buffer = vec![0i16; frames];
                while !flag.load(Ordering::Acquire) {
                    match reader.read(&mut buffer) {
                        Ok(()) => {
                            if !flag.load(Ordering::Acquire) {
                                sink.pcm(&buffer);
                            }
                        }
                        Err(error) => {
                            if !flag.load(Ordering::Acquire) {
                                sink.failed(error);
                            }
                            return;
                        }
                    }
                }
            })
            .map_err(|e| MicError::Failed(e.to_string()))?;
        match opened.recv() {
            Ok(Ok(())) => Ok(Self {
                stop,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => Err(MicError::Failed("capture thread ended early".into())),
        }
    }

    /// Asks the thread to finish after its current read and waits a bounded time for it.
    /// A thread that cannot be waited for (the caller's own, or one stalled in a read) is
    /// detached; it sees the flag and delivers nothing more.
    pub(super) fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return;
        };
        if thread.thread().id() == std::thread::current().id() {
            return;
        }
        let deadline = Instant::now() + STOP_WAIT;
        while !thread.is_finished() {
            if Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = thread.join();
    }
}

impl Drop for ReaderThread {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake(i16);
    impl Reader for Fake {
        fn read(&mut self, out: &mut [i16]) -> Result<(), MicError> {
            std::thread::sleep(std::time::Duration::from_millis(2));
            out.fill(self.0);
            Ok(())
        }
    }
    #[derive(Default)]
    struct Collect(Mutex<(usize, Vec<MicError>)>);
    impl PcmSink for Collect {
        fn pcm(&self, samples: &[i16]) {
            if let Ok(mut s) = self.0.lock() {
                s.0 += samples.len();
            }
        }
        fn failed(&self, error: MicError) {
            if let Ok(mut s) = self.0.lock() {
                s.1.push(error);
            }
        }
    }

    #[test]
    fn delivers_whole_buffers_until_stopped_and_reports_open_errors() {
        let sink = Arc::new(Collect::default());
        let mut thread = ReaderThread::spawn(|| Ok(Fake(5)), 16, sink.clone()).ok();
        assert!(thread.is_some());
        std::thread::sleep(std::time::Duration::from_millis(30));
        if let Some(t) = thread.as_mut() {
            t.stop();
        }
        let count = sink.0.lock().map(|s| s.0).unwrap_or(0);
        assert!(count >= 16 && count % 16 == 0);
        std::thread::sleep(std::time::Duration::from_millis(10));
        assert_eq!(sink.0.lock().map(|s| s.0).unwrap_or(0), count);

        let failed = ReaderThread::spawn(|| Err::<Fake, _>(MicError::NotFound), 16, sink);
        assert!(matches!(failed, Err(MicError::NotFound)));
    }

    struct Stalled(Arc<AtomicBool>);
    impl Reader for Stalled {
        fn read(&mut self, _: &mut [i16]) -> Result<(), MicError> {
            while !self.0.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        }
    }

    #[test]
    fn stopping_returns_while_a_read_is_stalled() {
        let release = Arc::new(AtomicBool::new(false));
        let device = Stalled(release.clone());
        let mut thread =
            ReaderThread::spawn(move || Ok(device), 4, Arc::new(Collect::default())).ok();
        assert!(thread.is_some());
        // Would never return if it joined unconditionally.
        if let Some(t) = thread.as_mut() {
            t.stop();
        }
        release.store(true, Ordering::Release);
    }

    struct DropsItself {
        thread: Mutex<Option<ReaderThread>>,
        dropped: Mutex<mpsc::Sender<()>>,
    }
    impl PcmSink for DropsItself {
        fn pcm(&self, _: &[i16]) {
            let thread = self.thread.lock().ok().and_then(|mut t| t.take());
            if thread.is_some() {
                drop(thread);
                if let Ok(done) = self.dropped.lock() {
                    let _ = done.send(());
                }
            }
        }
        fn failed(&self, _: MicError) {}
    }

    #[test]
    fn the_sink_may_drop_the_thread_that_calls_it() {
        let (done, finished) = mpsc::channel();
        let sink = Arc::new(DropsItself {
            thread: Mutex::new(None),
            dropped: Mutex::new(done),
        });
        let thread = ReaderThread::spawn(|| Ok(Fake(1)), 4, sink.clone()).ok();
        if let Ok(mut slot) = sink.thread.lock() {
            *slot = thread;
        }
        assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
