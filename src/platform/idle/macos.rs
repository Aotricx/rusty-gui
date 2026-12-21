//! `IOHIDSystem` `HIDIdleTime`.
use super::IdleError;
use std::ffi::{c_char, c_void};
use std::time::Duration;

type Cf = *mut c_void;
const UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT64: isize = 4;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(alloc: Cf, bytes: *const u8, len: isize, enc: u32, ext: u8) -> Cf;
    fn CFNumberGetValue(number: Cf, kind: isize, out: *mut c_void) -> u8;
    fn CFGetTypeID(value: Cf) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFRelease(value: Cf);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> Cf;
    fn IOServiceGetMatchingService(port: u32, matching: Cf) -> u32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: Cf, alloc: Cf, options: u32) -> Cf;
    fn IOObjectRelease(object: u32) -> i32;
}

pub(super) fn idle_time() -> Result<Duration, IdleError> {
    let err = |m: &str| IdleError::Unavailable(m.to_owned());
    // SAFETY: the name is a NUL-terminated literal; the matching dictionary is consumed by
    // `IOServiceGetMatchingService`.
    let entry =
        unsafe { IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr())) };
    if entry == 0 {
        return Err(err("IOHIDSystem is not present"));
    }
    let key = b"HIDIdleTime";
    // SAFETY: pointer and length describe a live ASCII buffer.
    let key = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null_mut(),
            key.as_ptr(),
            key.len() as isize,
            UTF8,
            0,
        )
    };
    // SAFETY: `entry` is a live registry entry and `key` a live CFString.
    let value = unsafe { IORegistryEntryCreateCFProperty(entry, key, std::ptr::null_mut(), 0) };
    // SAFETY: both objects were created above and are released once.
    unsafe {
        CFRelease(key);
        IOObjectRelease(entry);
    }
    if value.is_null() {
        return Err(err("HIDIdleTime is not published"));
    }
    let mut nanos: i64 = 0;
    // SAFETY: `value` is checked to be a CFNumber before it is read as one.
    let ok = unsafe {
        CFGetTypeID(value) == CFNumberGetTypeID()
            && CFNumberGetValue(value, K_CF_NUMBER_SINT64, (&raw mut nanos).cast()) != 0
    };
    // SAFETY: created by the property copy above.
    unsafe { CFRelease(value) };
    if ok && nanos >= 0 {
        Ok(Duration::from_nanos(nanos as u64))
    } else {
        Err(err("HIDIdleTime is not a number"))
    }
}
