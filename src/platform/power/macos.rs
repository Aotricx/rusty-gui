//! IOKit power assertions.
use super::{Mechanism, PowerError, Supply};
use std::ffi::{c_char, c_void};

pub(super) const MECHANISM: Mechanism = Mechanism::IoPmAssertion;

type Cf = *mut c_void;
const UTF8: u32 = 0x0800_0100;
const ASSERTION_LEVEL_ON: u32 = 255;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(alloc: Cf, bytes: *const u8, len: isize, enc: u32, ext: u8) -> Cf;
    fn CFRelease(value: Cf);
    fn CFEqual(a: Cf, b: Cf) -> u8;
    fn CFArrayGetCount(array: Cf) -> isize;
    fn CFArrayGetValueAtIndex(array: Cf, index: isize) -> Cf;
    fn CFDictionaryGetValue(dictionary: Cf, key: Cf) -> Cf;
    fn CFGetTypeID(value: Cf) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: Cf, kind: isize, out: *mut c_void) -> u8;
}

const NUMBER_SINT32: isize = 3;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: Cf, level: u32, name: Cf, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
    fn IOPSCopyPowerSourcesInfo() -> Cf;
    fn IOPSCopyPowerSourcesList(info: Cf) -> Cf;
    fn IOPSGetPowerSourceDescription(info: Cf, source: Cf) -> Cf;
    fn IOPSGetProvidingPowerSourceType(info: Cf) -> Cf;
}

/// A CoreFoundation object this module owns.
struct Owned(Cf);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a live object from a Create or Copy call, released once.
            unsafe { CFRelease(self.0) };
        }
    }
}

/// Whether two CoreFoundation values say the same. Neither has to exist.
fn same(value: Cf, text: &str) -> bool {
    let text = Owned(cfstr(text));
    // SAFETY: both are live objects, checked for null first.
    !value.is_null() && !text.0.is_null() && unsafe { CFEqual(value, text.0) } != 0
}

/// The number behind `key`, from a live dictionary.
fn number(dictionary: Cf, key: &str) -> Option<i32> {
    let key = Owned(cfstr(key));
    if key.0.is_null() {
        return None;
    }
    let mut out = 0i32;
    // SAFETY: the dictionary and the key are live. The value belongs to the dictionary, is checked
    // for its type, and is read into a matching integer.
    unsafe {
        let value = CFDictionaryGetValue(dictionary, key.0);
        (!value.is_null()
            && CFGetTypeID(value) == CFNumberGetTypeID()
            && CFNumberGetValue(value, NUMBER_SINT32, std::ptr::from_mut(&mut out).cast()) != 0)
            .then_some(out)
    }
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Cf;
    fn sel_registerName(name: *const c_char) -> Cf;
    fn class_respondsToSelector(class: Cf, selector: Cf) -> u8;
    fn objc_msgSend();
}

pub(super) fn saving() -> bool {
    // SAFETY: names are C strings. `processInfo` returns a shared object that lives as long as the
    // process, and the second message goes out only where its class knows it (macOS 12).
    unsafe {
        let class = objc_getClass(c"NSProcessInfo".as_ptr());
        let low = sel_registerName(c"isLowPowerModeEnabled".as_ptr());
        if class.is_null() || class_respondsToSelector(class, low) == 0 {
            return false;
        }
        let object: unsafe extern "C" fn(Cf, Cf) -> Cf =
            std::mem::transmute(objc_msgSend as *const c_void);
        let flag: unsafe extern "C" fn(Cf, Cf) -> u8 =
            std::mem::transmute(objc_msgSend as *const c_void);
        let info = object(class, sel_registerName(c"processInfo".as_ptr()));
        !info.is_null() && flag(info, low) & 1 != 0
    }
}

pub(super) fn supply() -> Option<Supply> {
    // SAFETY: a call without arguments. The result is owned here.
    let info = Owned(unsafe { IOPSCopyPowerSourcesInfo() });
    if info.0.is_null() {
        return None;
    }
    // SAFETY: `info` is live. The first result is borrowed from it, the second owned here.
    let (runs_on, list) = unsafe {
        (
            IOPSGetProvidingPowerSourceType(info.0),
            Owned(IOPSCopyPowerSourcesList(info.0)),
        )
    };
    let mut supply = Supply {
        on_battery: same(runs_on, "Battery Power") || same(runs_on, "UPS Power"),
        percent: None,
        battery: false,
    };
    if list.0.is_null() {
        return Some(supply);
    }
    // SAFETY: `list` is a live array.
    for index in 0..unsafe { CFArrayGetCount(list.0) } {
        // SAFETY: the index is in range, and both objects are borrowed from live ones.
        let source =
            unsafe { IOPSGetPowerSourceDescription(info.0, CFArrayGetValueAtIndex(list.0, index)) };
        if source.is_null() {
            continue;
        }
        let kind = Owned(cfstr("Type"));
        // SAFETY: a live dictionary and key.
        let kind = unsafe { CFDictionaryGetValue(source, kind.0) };
        if !same(kind, "InternalBattery") {
            continue;
        }
        supply.battery = true;
        let (now, full) = (
            number(source, "Current Capacity"),
            number(source, "Max Capacity"),
        );
        supply.percent = now
            .zip(full.filter(|full| *full > 0))
            .and_then(|(now, full)| u8::try_from(now.max(0) * 100 / full).ok())
            .map(|percent| percent.min(100));
    }
    Some(supply)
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
    release: fn(u32),
}

fn release_assertion(id: u32) {
    // SAFETY: `id` came from a successful create and is released once.
    unsafe { IOPMAssertionRelease(id) };
}

impl Hold {
    pub(super) fn acquire_lid(_reason: &str) -> Result<Self, PowerError> {
        Err(PowerError::Unavailable(
            "macOS puts a MacBook to sleep when its lid closes unless a display and power are connected".into(),
        ))
    }

    pub(super) fn acquire(reason: &str) -> Result<Self, PowerError> {
        let name = cfstr(reason);
        let idle = assert_kind("PreventUserIdleSystemSleep", name);
        // Like `caffeinate -s`: also hold off system sleep while on mains power.
        let system = assert_kind("PreventSystemSleep", name);
        // SAFETY: `name` was created above; IOKit copied what it needs.
        unsafe { CFRelease(name) };
        Self::collect(idle, system, release_assertion)
    }

    /// The idle assertion is required. Whatever was created is owned by a `Hold` before
    /// its failure is returned, so dropping that releases it.
    fn collect(
        idle: Result<u32, i32>,
        system: Result<u32, i32>,
        release: fn(u32),
    ) -> Result<Self, PowerError> {
        let mut hold = Self {
            ids: system.into_iter().collect(),
            release,
        };
        let first =
            idle.map_err(|code| PowerError::Failed(format!("IOPMAssertion error {code}")))?;
        hold.ids.insert(0, first);
        Ok(hold)
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        for id in self.ids.drain(..) {
            (self.release)(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn a_failed_idle_assertion_releases_the_other_one() {
        static RELEASED: AtomicU32 = AtomicU32::new(0);
        fn release(id: u32) {
            RELEASED.fetch_add(id, Ordering::SeqCst);
        }
        assert!(Hold::collect(Err(-1), Ok(7), release).is_err());
        assert_eq!(RELEASED.load(Ordering::SeqCst), 7);
    }
}

pub(super) fn wait_through_sleep(time: std::time::Duration) -> bool {
    use std::ffi::c_int;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    #[repr(C)]
    struct KEvent {
        ident: usize,
        filter: i16,
        flags: u16,
        fflags: u32,
        data: isize,
        udata: *mut c_void,
    }
    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }
    unsafe extern "C" {
        fn kqueue() -> c_int;
        fn kevent(
            kq: c_int,
            changes: *const KEvent,
            nchanges: c_int,
            events: *mut KEvent,
            nevents: c_int,
            timeout: *const Timespec,
        ) -> c_int;
    }
    const EVFILT_TIMER: i16 = -7;
    const EV_ADD_ONESHOT: u16 = 0x11;
    const EV_ERROR: u16 = 0x4000;
    const NOTE_NSECONDS: u32 = 4;
    const NOTE_MACH_CONTINUOUS_TIME: u32 = 0x80;
    // SAFETY: takes no arguments, and returns a new descriptor or -1.
    let kq = unsafe { kqueue() };
    if kq < 0 {
        return false;
    }
    // SAFETY: a fresh descriptor that nobody else has.
    let kq = unsafe { OwnedFd::from_raw_fd(kq) };
    let mut event = KEvent {
        ident: 1,
        filter: EVFILT_TIMER,
        flags: EV_ADD_ONESHOT,
        fflags: NOTE_NSECONDS | NOTE_MACH_CONTINUOUS_TIME,
        data: isize::try_from(time.as_nanos()).unwrap_or(isize::MAX),
        udata: std::ptr::null_mut(),
    };
    let mut changes = 1;
    loop {
        let one = &raw mut event;
        // SAFETY: one live event, read as the change and then written as the answer. Without a
        // timeout the call ends with the timer.
        let n = unsafe { kevent(kq.as_raw_fd(), one, changes, one, 1, std::ptr::null()) };
        if n > 0 {
            return event.flags & EV_ERROR == 0;
        }
        // A signal ends the call after the timer was set.
        if n == 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return false;
        }
        changes = 0;
    }
}
