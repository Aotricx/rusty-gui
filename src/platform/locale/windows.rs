//! `GetLocaleInfoEx` for the signed-in user, including the formats they changed themselves.
use crate::locale::Formats;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocaleInfoEx(name: *const u16, kind: u32, data: *mut u16, len: i32) -> i32;
}

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    clock: [u16; 4],
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(time: *mut SystemTime);
}

/// The day on the clock of the user.
pub(crate) fn today() -> Option<crate::SimpleDate> {
    let mut now = SystemTime::default();
    // SAFETY: the call fills the structure, which has the layout of `SYSTEMTIME`.
    unsafe { GetLocalTime(&mut now) };
    let part = |n: u16| u8::try_from(n).ok();
    crate::SimpleDate::new(i32::from(now.year), part(now.month)?, part(now.day)?)
}

const LOCALE_SSHORTDATE: u32 = 0x1f;
const LOCALE_S1159: u32 = 0x28;
const LOCALE_S2359: u32 = 0x29;
const LOCALE_SNAME: u32 = 0x5c;
const LOCALE_SSHORTTIME: u32 = 0x79;
const LOCALE_IFIRSTDAYOFWEEK: u32 = 0x100c;

/// The window procedure hears `WM_SETTINGCHANGE`, so there is nothing to register.
pub(crate) fn observe() {}

fn info(kind: u32) -> Option<String> {
    let mut buf = [0u16; 128];
    // SAFETY: a null name is the user's locale, and the buffer outlives the call.
    let len =
        unsafe { GetLocaleInfoEx(std::ptr::null(), kind, buf.as_mut_ptr(), buf.len() as i32) };
    // The length counts the terminating zero.
    let len = usize::try_from(len).ok()?.checked_sub(1)?;
    String::from_utf16(buf.get(..len)?).ok()
}

/// The language the user reads, such as `zh-TW`.
pub(crate) fn language() -> Option<String> {
    info(LOCALE_SNAME)
}

pub(crate) fn read() -> Option<Formats> {
    let mut formats = Formats::for_tag(&info(LOCALE_SNAME)?);
    if let Some(date) = info(LOCALE_SSHORTDATE) {
        formats.set_numeric(&date);
    }
    if let Some(time) = info(LOCALE_SSHORTTIME) {
        // Windows marks AM and PM with `tt`.
        formats.set_time(&time.replace("tt", "a").replace('t', "a"));
    }
    if let (Some(am), Some(pm)) = (info(LOCALE_S1159), info(LOCALE_S2359)) {
        formats.set_periods(&am, &pm);
    }
    // Windows counts from Monday.
    match info(LOCALE_IFIRSTDAYOFWEEK).and_then(|d| d.parse::<u8>().ok()) {
        Some(day) if day < 7 => Some(formats.with_first_weekday(day + 1)),
        _ => Some(formats),
    }
}
