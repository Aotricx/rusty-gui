//! `SetThreadExecutionState`, which applies to the calling thread, so a parked thread owns it.
use super::{Mechanism, PowerError, Supply};
use std::sync::mpsc;
use std::thread::JoinHandle;

pub(super) const MECHANISM: Mechanism = Mechanism::ExecutionState;

const ES_CONTINUOUS: u32 = 0x8000_0000;
const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
    fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
}

/// `SYSTEM_POWER_STATUS`.
#[repr(C)]
#[derive(Default)]
struct SystemPowerStatus {
    ac_line: u8,
    battery_flag: u8,
    battery_percent: u8,
    system_flag: u8,
    battery_life: u32,
    battery_full_life: u32,
}

impl SystemPowerStatus {
    fn read(&self) -> Option<Supply> {
        // 255 stands for "unknown" in each field, 128 for a computer without a battery.
        let battery = self.battery_flag != 255 && self.battery_flag & 128 == 0;
        Some(Supply {
            on_battery: match self.ac_line {
                0 => true,
                1 => false,
                _ => return None,
            },
            percent: (battery && self.battery_percent <= 100).then_some(self.battery_percent),
            battery,
        })
    }
}

pub(super) fn supply() -> Option<Supply> {
    let mut status = SystemPowerStatus::default();
    // SAFETY: the struct has the documented layout and is written once during the call.
    (unsafe { GetSystemPowerStatus(&mut status) } != 0)
        .then(|| status.read())
        .flatten()
}

pub(super) fn saving() -> bool {
    let mut status = SystemPowerStatus::default();
    // SAFETY: the struct has the documented layout and is written once during the call.
    let known = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    known && status.system_flag == 1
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

pub(super) fn wait_through_sleep(time: std::time::Duration) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemTimePreciseAsFileTime(out: *mut [u32; 2]);
        fn CreateWaitableTimerW(
            security: *const c_void,
            manual: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn SetWaitableTimer(
            timer: *mut c_void,
            due: *const i64,
            period: i32,
            done: *const c_void,
            argument: *const c_void,
            wake_the_computer: i32,
        ) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    // A due time of the wall clock: since Windows 8 a relative one leaves out the sleep.
    // The precise clock, because the other one is up to 16 ms behind and the wait that much short.
    let mut now = [0u32; 2];
    let hundred_ns = i64::try_from(time.as_nanos().div_ceil(100)).unwrap_or(i64::MAX);
    // SAFETY: the structs are live and have the documented layout, the timer is the one made here,
    // and it is closed once.
    unsafe {
        GetSystemTimePreciseAsFileTime(&raw mut now);
        let now = (i64::from(now[1]) << 32) | i64::from(now[0]);
        let due = now.saturating_add(hundred_ns);
        let timer = CreateWaitableTimerW(std::ptr::null(), 1, std::ptr::null());
        if timer.is_null() {
            return false;
        }
        let set = SetWaitableTimer(
            timer,
            &raw const due,
            0,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        let over = set != 0 && WaitForSingleObject(timer, u32::MAX) == 0;
        CloseHandle(timer);
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(ac_line: u8, battery_flag: u8, battery_percent: u8) -> Option<Supply> {
        SystemPowerStatus {
            ac_line,
            battery_flag,
            battery_percent,
            ..SystemPowerStatus::default()
        }
        .read()
    }

    #[test]
    fn a_desktop_a_laptop_and_a_silent_machine_are_told_apart() {
        let seen = |s: Option<Supply>| s.map(|s| (s.on_battery, s.percent, s.battery));
        assert_eq!(seen(status(0, 1, 64)), Some((true, Some(64), true)));
        assert_eq!(seen(status(1, 8, 100)), Some((false, Some(100), true)));
        assert_eq!(seen(status(1, 128, 255)), Some((false, None, false)));
        assert_eq!(seen(status(255, 255, 255)), None);
    }
}
