//! CoreFoundation's locale: the region, clock, first weekday and formats of the system settings.
use crate::locale::Formats;
use std::ffi::{c_char, c_void};
use std::ptr::null_mut;

type Cf = *mut c_void;
type Notify = extern "C" fn(Cf, *mut c_void, Cf, Cf, Cf);
const UTF8: u32 = 0x0800_0100;
const NO_STYLE: isize = 0;
const SHORT_STYLE: isize = 1;
const DELIVER_IMMEDIATELY: isize = 4;
/// Templates of the spelled dates, in the order `Formats::set_spelled` takes.
const SPELLED: [&str; 8] = [
    "MMMd",
    "yMMMd",
    "MMMMd",
    "yMMMMd",
    "EEEMMMd",
    "EEEEMMMMd",
    "yEEEEMMMMd",
    "yMMMM",
];

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFLocaleCurrentLocaleDidChangeNotification: Cf;
    static kCFDateFormatterAMSymbol: Cf;
    static kCFDateFormatterPMSymbol: Cf;
    fn CFLocaleCopyCurrent() -> Cf;
    fn CFLocaleCreate(alloc: Cf, id: Cf) -> Cf;
    fn CFLocaleGetIdentifier(locale: Cf) -> Cf;
    fn CFCalendarCopyCurrent() -> Cf;
    #[cfg(test)]
    fn CFCalendarCreateWithIdentifier(alloc: Cf, id: Cf) -> Cf;
    #[cfg(test)]
    fn CFCalendarSetLocale(calendar: Cf, locale: Cf);
    fn CFCalendarGetFirstWeekday(calendar: Cf) -> isize;
    fn CFDateFormatterCreate(alloc: Cf, locale: Cf, date: isize, time: isize) -> Cf;
    fn CFDateFormatterGetFormat(formatter: Cf) -> Cf;
    fn CFDateFormatterCopyProperty(formatter: Cf, key: Cf) -> Cf;
    fn CFDateFormatterCreateDateFormatFromTemplate(
        alloc: Cf,
        template: Cf,
        options: usize,
        locale: Cf,
    ) -> Cf;
    fn CFNotificationCenterGetLocalCenter() -> Cf;
    fn CFNotificationCenterAddObserver(
        center: Cf,
        observer: Cf,
        callback: Notify,
        name: Cf,
        object: Cf,
        behavior: isize,
    );
    fn CFStringCreateWithBytes(alloc: Cf, bytes: *const u8, len: isize, enc: u32, ext: u8) -> Cf;
    fn CFStringGetCString(s: Cf, buf: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFGetTypeID(value: Cf) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFRelease(value: Cf);
}

/// An object this process owns one reference of.
struct Owned(Cf);

impl Owned {
    fn new(value: Cf) -> Option<Self> {
        (!value.is_null()).then_some(Self(value))
    }
    fn text(text: &str) -> Option<Self> {
        // SAFETY: the pointer and length describe a live UTF-8 string.
        Self::new(unsafe {
            CFStringCreateWithBytes(null_mut(), text.as_ptr(), text.len() as isize, UTF8, 0)
        })
    }
    /// The Gregorian English formats of a region.
    fn locale(id: &str) -> Option<Self> {
        let id = Self::text(id)?;
        // SAFETY: `id` is a live string.
        Self::new(unsafe { CFLocaleCreate(null_mut(), id.0) })
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: created with one reference, released once.
        unsafe { CFRelease(self.0) }
    }
}

/// The text of a string this function does not take over.
fn string(value: Cf) -> Option<String> {
    let mut buf = [0 as c_char; 256];
    // SAFETY: the value is checked to be a string and the buffer holds its size.
    let ok = !value.is_null()
        && unsafe {
            CFGetTypeID(value) == CFStringGetTypeID()
                && CFStringGetCString(value, buf.as_mut_ptr(), buf.len() as isize, UTF8) != 0
        };
    // SAFETY: a successful copy ends with a zero.
    ok.then(|| unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) })
        .and_then(|s| s.to_str().ok())
        .map(str::to_owned)
}

fn template(locale: &Owned, text: &str) -> Option<String> {
    let text = Owned::text(text)?;
    // SAFETY: both objects are live.
    let made = Owned::new(unsafe {
        CFDateFormatterCreateDateFormatFromTemplate(null_mut(), text.0, 0, locale.0)
    })?;
    string(made.0)
}

fn formats(locale: &Owned, calendar: &Owned) -> Option<Formats> {
    // SAFETY: the locale is live and keeps its identifier.
    let id = string(unsafe { CFLocaleGetIdentifier(locale.0) })?;
    let mut formats = Formats::for_tag(&id);
    // The words are English, so the order comes from English as this region writes it.
    let region = crate::locale::region_of(&id).unwrap_or_else(|| "US".into());
    let english = Owned::locale(&format!("en_{region}"))?;
    let spelled: Vec<String> = SPELLED
        .iter()
        .map(|t| template(&english, t).unwrap_or_default())
        .collect();
    formats.set_spelled(&spelled);
    // The locale carries the 12 or 24-hour choice. A language that needs another word for the
    // hour or the half of the day keeps the English pattern.
    if let Some(own) = template(locale, "jmm") {
        formats = formats.with_hour12(own.contains(['a', 'b', 'B', 'h', 'K']));
        if let Some(near) = template(&english, "jmm") {
            if near.contains('a') == formats.hour12() {
                formats.set_time(&near);
            }
        }
    }
    if let Some(near) = template(&english, "yMd") {
        formats.set_numeric(&near);
    }
    // SAFETY: the locale is live. The formatter is released by `Owned`.
    let short =
        Owned::new(unsafe { CFDateFormatterCreate(null_mut(), locale.0, SHORT_STYLE, NO_STYLE) });
    if let Some(short) = &short {
        // SAFETY: the formatter owns its format.
        if let Some(own) = string(unsafe { CFDateFormatterGetFormat(short.0) }) {
            formats.set_numeric(&own);
        }
    }
    // SAFETY: as above, with the English locale.
    let words =
        Owned::new(unsafe { CFDateFormatterCreate(null_mut(), english.0, NO_STYLE, SHORT_STYLE) });
    if let Some(words) = &words {
        // SAFETY: the keys are framework constants and each copy is owned.
        let symbol = |key| {
            Owned::new(unsafe { CFDateFormatterCopyProperty(words.0, key) })
                .and_then(|v| string(v.0))
        };
        // SAFETY: framework constants.
        let (am, pm) = unsafe { (kCFDateFormatterAMSymbol, kCFDateFormatterPMSymbol) };
        if let (Some(am), Some(pm)) = (symbol(am), symbol(pm)) {
            formats.set_periods(&am, &pm);
        }
    }
    // SAFETY: the calendar is live. It counts from Sunday = 1.
    let first = unsafe { CFCalendarGetFirstWeekday(calendar.0) };
    Some(match u8::try_from(first) {
        Ok(day @ 1..=7) => formats.with_first_weekday(day - 1),
        _ => formats,
    })
}

pub(crate) fn read() -> Option<Formats> {
    // SAFETY: both return owned objects.
    let locale = Owned::new(unsafe { CFLocaleCopyCurrent() })?;
    let calendar = Owned::new(unsafe { CFCalendarCopyCurrent() })?;
    formats(&locale, &calendar)
}

/// The formats of a region without the owner's own changes.
#[cfg(test)]
pub(crate) fn read_named(id: &str) -> Option<Formats> {
    let locale = Owned::locale(id)?;
    let kind = Owned::text("gregorian")?;
    // SAFETY: every object is live, and the calendar keeps the locale it is given.
    let calendar = unsafe {
        let calendar = Owned::new(CFCalendarCreateWithIdentifier(null_mut(), kind.0))?;
        CFCalendarSetLocale(calendar.0, locale.0);
        calendar
    };
    formats(&locale, &calendar)
}

extern "C" fn changed(_: Cf, _: *mut c_void, _: Cf, _: Cf, _: Cf) {
    crate::locale::refresh();
}

/// Listens until the process ends. The notice arrives on the thread that posts it, which the
/// shared formats allow.
pub(crate) fn observe() {
    // SAFETY: the callback is a function of this program and needs no observer object.
    unsafe {
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetLocalCenter(),
            null_mut(),
            changed,
            kCFLocaleCurrentLocaleDidChangeNotification,
            null_mut(),
            DELIVER_IMMEDIATELY,
        );
    }
}
