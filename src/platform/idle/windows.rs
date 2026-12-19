//! `GetLastInputInfo`.
use super::IdleError;
use std::time::Duration;

#[repr(C)]
struct LastInputInfo {
    size: u32,
    time: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount() -> u32;
}

pub(super) fn idle_time() -> Result<Duration, IdleError> {
    let mut info = LastInputInfo {
        size: size_of::<LastInputInfo>() as u32,
        time: 0,
    };
    // SAFETY: `info` is a valid, correctly sized out structure.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return Err(IdleError::Unavailable("GetLastInputInfo failed".into()));
    }
    // SAFETY: no arguments. Both values are 32-bit millisecond ticks that wrap together.
    let now = unsafe { GetTickCount() };
    Ok(Duration::from_millis(u64::from(
        now.wrapping_sub(info.time),
    )))
}
