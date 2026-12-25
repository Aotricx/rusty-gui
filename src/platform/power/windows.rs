//! `SetThreadExecutionState`, which applies to the calling thread, so a parked thread owns it.
use super::{Mechanism, PowerError};
use std::sync::mpsc;
use std::thread::JoinHandle;

pub(super) const MECHANISM: Mechanism = Mechanism::ExecutionState;

const ES_CONTINUOUS: u32 = 0x8000_0000;
const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
}

pub(super) struct Hold {
    release: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Hold {
    pub(super) fn acquire_lid(_reason: &str) -> Result<Self, PowerError> {
        Err(PowerError::Unavailable(
            "the power plan of Windows decides what closing the lid does".into(),
        ))
    }

    pub(super) fn acquire(_reason: &str) -> Result<Self, PowerError> {
        let (release, wait) = mpsc::channel::<()>();
        let (ready_tx, ready) = mpsc::channel::<bool>();
        let thread = std::thread::Builder::new()
            .name("keep-awake".into())
            .spawn(move || {
                // SAFETY: plain Win32 call with documented flag values.
                let held =
                    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) } != 0;
                let _ = ready_tx.send(held);
                if held {
                    // Blocks until the guard drops (the sender disconnects).
                    let _ = wait.recv();
                    // SAFETY: clears this thread's continuous state.
                    unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
                }
            })
            .map_err(|e| PowerError::Failed(e.to_string()))?;
        match ready.recv() {
            Ok(true) => Ok(Self {
                release: Some(release),
                thread: Some(thread),
            }),
            _ => {
                let _ = thread.join();
                Err(PowerError::Failed("SetThreadExecutionState failed".into()))
            }
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.release.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
