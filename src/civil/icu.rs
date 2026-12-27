//! Zones by name on Windows. Its own list knows only names such as `W. Europe Standard Time`, but
//! the library for languages that comes with Windows 10 since version 1903 has the IANA ones.

use super::{LocalType, TimeZone};
use std::ffi::{CStr, c_char, c_void};
use std::mem::transmute;
use std::ptr::null_mut;
use std::sync::OnceLock;

/// `UErrorCode`: above zero it failed, below it only warns.
type Status = i32;
type Calendar = *mut c_void;

/// What is needed of `icu.dll`, as `ucal.h` declares it.
struct Icu {
    open: Open,
    close: Close,
    set: Set,
    get: Get,
    change: Change,
    canonical: Canonical,
    of_windows: OfWindows,
}
type Open = unsafe extern "C" fn(*const u16, i32, *const c_char, i32, *mut Status) -> Calendar;
type Close = unsafe extern "C" fn(Calendar);
type Set = unsafe extern "C" fn(Calendar, f64, *mut Status);
type Get = unsafe extern "C" fn(Calendar, i32, *mut Status) -> i32;
type Change = unsafe extern "C" fn(Calendar, i32, *mut f64, *mut Status) -> i8;
type Canonical = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i8, *mut Status) -> i32;
type OfWindows =
    unsafe extern "C" fn(*const u16, i32, *const c_char, *mut u16, i32, *mut Status) -> i32;

#[link(name = "kernel32")]
#[allow(unsafe_code)]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *const c_void;
}
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;

#[allow(unsafe_code)]
fn icu() -> Option<&'static Icu> {
    static ICU: OnceLock<Option<Icu>> = OnceLock::new();
    ICU.get_or_init(|| {
        let name: Vec<u16> = "icu.dll\0".encode_utf16().collect();
        // SAFETY: a name that ends in zero, looked for only in the folder of the system. The
        // library stays loaded, and each function has the type `ucal.h` gives it.
        unsafe {
            let module = LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return None;
            }
            let find = |name: &CStr| {
                let found = GetProcAddress(module, name.as_ptr());
                (!found.is_null()).then_some(found)
            };
            type Found = *const c_void;
            Some(Icu {
                open: transmute::<Found, Open>(find(c"ucal_open")?),
                close: transmute::<Found, Close>(find(c"ucal_close")?),
                set: transmute::<Found, Set>(find(c"ucal_setMillis")?),
                get: transmute::<Found, Get>(find(c"ucal_get")?),
                change: transmute::<Found, Change>(find(c"ucal_getTimeZoneTransitionDate")?),
                canonical: transmute::<Found, Canonical>(find(c"ucal_getCanonicalTimeZoneID")?),
                of_windows: transmute::<Found, OfWindows>(find(c"ucal_getTimeZoneIDForWindowsID")?),
            })
        }
    })
    .as_ref()
}

/// The IANA name of the zone that Windows calls `key`.
#[allow(unsafe_code)]
pub(super) fn name(key: &[u16]) -> Option<String> {
    let icu = icu()?;
    let mut name = [0_u16; 128];
    let mut status = 0;
    // SAFETY: both texts are given with their lengths. Without a region it is the usual zone.
    let length = unsafe {
        (icu.of_windows)(
            key.as_ptr(),
            i32::try_from(key.len()).ok()?,
            std::ptr::null(),
            name.as_mut_ptr(),
            name.len() as i32,
            &mut status,
        )
    };
    let name = name.get(..usize::try_from(length).ok()?)?;
    (status <= 0 && !name.is_empty())
        .then(|| String::from_utf16(name).ok())
        .flatten()
}

/// The zone `name` with its changes from 1970 to 2099. `None` for a name nobody knows.
#[allow(unsafe_code)]
pub(super) fn zone(name: &str) -> Option<TimeZone> {
    const GREGORIAN: i32 = 1;
    // `UCalendarDateFields`.
    const ZONE_OFFSET: i32 = 15;
    const DST_OFFSET: i32 = 16;
    const NEXT: i32 = 0;
    const END: f64 = 4_102_444_800_000.; // 2100
    let icu = icu()?;
    let name: Vec<u16> = name.encode_utf16().collect();
    let length = i32::try_from(name.len()).ok()?;
    let mut status = 0;
    let (mut unused, mut known) = ([0_u16; 128], 0);
    // A calendar takes every name, and one that nobody knows for UTC.
    // SAFETY: both texts are given with their lengths, and the others are valid for the call.
    unsafe {
        (icu.canonical)(
            name.as_ptr(),
            length,
            unused.as_mut_ptr(),
            unused.len() as i32,
            &mut known,
            &mut status,
        );
    }
    if status > 0 || known == 0 {
        return None;
    }
    // SAFETY: the name is given with its length, and the region with a zero at its end.
    let calendar = unsafe {
        (icu.open)(
            name.as_ptr(),
            length,
            c"en".as_ptr(),
            GREGORIAN,
            &mut status,
        )
    };
    if calendar.is_null() {
        return None;
    }
    let mut zone: Option<TimeZone> = None;
    let mut at = 0.;
    // SAFETY: `calendar` is open until the end of the block, and used only here.
    unsafe {
        while status <= 0 && at < END {
            (icu.set)(calendar, at, &mut status);
            let summer = (icu.get)(calendar, DST_OFFSET, &mut status);
            let offset = ((icu.get)(calendar, ZONE_OFFSET, &mut status) + summer) / 1000;
            let kind = LocalType {
                offset,
                dst: summer != 0,
            };
            let mut next = 0.;
            let more = (icu.change)(calendar, NEXT, &mut next, &mut status) != 0;
            let Some(zone) = &mut zone else {
                zone = Some(TimeZone::fixed(offset));
                at = if more { next } else { END };
                continue;
            };
            let last = zone.indices.last().map_or(0, |i| usize::from(*i));
            if zone.types[last].offset != offset {
                let place = zone.types.iter().position(|known| *known == kind);
                let index = place.unwrap_or(zone.types.len());
                if place.is_none() {
                    zone.types.push(kind);
                }
                let Ok(index) = u8::try_from(index) else {
                    break;
                };
                zone.transitions.push((at / 1000.) as i64);
                zone.indices.push(index);
            }
            if !more || next <= at {
                break;
            }
            at = next;
        }
        (icu.close)(calendar);
    }
    zone.filter(|_| status <= 0)
}
