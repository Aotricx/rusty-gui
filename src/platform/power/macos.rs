//! IOKit power assertions.
use super::{Mechanism, PowerError};
use std::ffi::c_void;

pub(super) const MECHANISM: Mechanism = Mechanism::IoPmAssertion;

type Cf = *mut c_void;
const UTF8: u32 = 0x0800_0100;
const ASSERTION_LEVEL_ON: u32 = 255;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(alloc: Cf, bytes: *const u8, len: isize, enc: u32, ext: u8) -> Cf;
    fn CFRelease(value: Cf);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: Cf, level: u32, name: Cf, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

fn cfstr(s: &str) -> Cf {
    // SAFETY: pointer and length describe a live UTF-8 buffer.
    unsafe { CFStringCreateWithBytes(std::ptr::null_mut(), s.as_ptr(), s.len() as isize, UTF8, 0) }
}

fn assert_kind(kind: &str, name: Cf) -> Result<u32, i32> {
    let kind = cfstr(kind);
    let mut id = 0u32;
    // SAFETY: both CFStrings are live and `id` is a valid out pointer.
    let status = unsafe { IOPMAssertionCreateWithName(kind, ASSERTION_LEVEL_ON, name, &mut id) };
    // SAFETY: `kind` was created above and is no longer used.
    unsafe { CFRelease(kind) };
    if status == 0 { Ok(id) } else { Err(status) }
}

pub(super) struct Hold {
    ids: Vec<u32>,
}

impl Hold {
    pub(super) fn acquire(reason: &str) -> Result<Self, PowerError> {
        let name = cfstr(reason);
        let idle = assert_kind("PreventUserIdleSystemSleep", name);
        // Like `caffeinate -s`: also hold off system sleep while on mains power.
        let system = assert_kind("PreventSystemSleep", name);
        // SAFETY: `name` was created above; IOKit copied what it needs.
        unsafe { CFRelease(name) };
        let mut ids = Vec::new();
        let first =
            idle.map_err(|code| PowerError::Failed(format!("IOPMAssertion error {code}")))?;
        ids.push(first);
        if let Ok(id) = system {
            ids.push(id);
        }
        Ok(Self { ids })
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        for id in self.ids.drain(..) {
            // SAFETY: `id` came from a successful create and is released once.
            unsafe { IOPMAssertionRelease(id) };
        }
    }
}
