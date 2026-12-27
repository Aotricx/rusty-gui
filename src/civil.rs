//! Civil time: local UTC offset detection and calendar/clock formatting, in pure `std`.
//!
//! * [`TimeZone`] parses TZif files (RFC 8536, versions 1 to 4 including the POSIX TZ
//!   footer used by "slim" files) and answers "what is the UTC offset at this instant?".
//!   [`local_time_zone`] reads `/etc/localtime` once per process, and on Windows the rules
//!   of the zone set there.
//! * [`CivilDateTime`] converts Unix seconds to a proleptic Gregorian date and time.
//! * `format_*` helpers produce short English labels for chat lists and timestamps.
//!
//! Everything is deterministic given a zone, so it is test-friendly: pass an explicit
//! offset or [`TimeZone`] instead of reading the machine's clock or zone.

use std::sync::OnceLock;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(any(windows, test))]
mod windows;

const SECS_PER_DAY: i64 = 86_400;

/// Full English month names.
pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Full English weekday names, Sunday first.
pub const WEEKDAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Days since 1970-01-01 for a proleptic Gregorian date (`month` is `1..=12`).
#[must_use]
pub const fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let y = if month <= 2 {
        year as i64 - 1
    } else {
        year as i64
    };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Proleptic Gregorian `(year, month, day)` for a count of days since 1970-01-01.
#[must_use]
pub const fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as i32;
    (year, month, day)
}

/// Whether `year` is a Gregorian leap year.
#[must_use]
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Days in `month` (`1..=12`) of `year`; `0` for an invalid month.
#[must_use]
pub const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// A broken-down calendar date and wall-clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilDateTime {
    /// Proleptic Gregorian year.
    pub year: i32,
    /// Month `1..=12`.
    pub month: u8,
    /// Day of month `1..=31`.
    pub day: u8,
    /// Hour `0..=23`.
    pub hour: u8,
    /// Minute `0..=59`.
    pub minute: u8,
    /// Second `0..=59`.
    pub second: u8,
}

impl CivilDateTime {
    /// Converts Unix seconds to civil time at a fixed `offset_seconds` east of UTC.
    #[must_use]
    pub fn from_unix(unix_seconds: i64, offset_seconds: i32) -> Self {
        let local = unix_seconds.saturating_add(i64::from(offset_seconds));
        let days = local.div_euclid(SECS_PER_DAY);
        let rem = local.rem_euclid(SECS_PER_DAY);
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (rem / 3600) as u8,
            minute: (rem % 3600 / 60) as u8,
            second: (rem % 60) as u8,
        }
    }

    /// Converts this wall-clock time at `offset_seconds` east of UTC back to Unix seconds.
    #[must_use]
    pub fn to_unix(self, offset_seconds: i32) -> i64 {
        days_from_civil(self.year, self.month, self.day) * SECS_PER_DAY
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
            - i64::from(offset_seconds)
    }

    /// Day of week with Sunday = 0 through Saturday = 6.
    #[must_use]
    pub fn weekday(self) -> u8 {
        // 1970-01-01 was a Thursday.
        (days_from_civil(self.year, self.month, self.day) + 4).rem_euclid(7) as u8
    }

    /// Days since 1970-01-01 of this calendar date.
    #[must_use]
    pub fn day_number(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    /// `2026-12-18`.
    #[must_use]
    pub fn format_iso_date(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `2026-12-18T09:05:03` (no zone designator).
    #[must_use]
    pub fn format_iso(self) -> String {
        format!(
            "{}T{:02}:{:02}:{:02}",
            self.format_iso_date(),
            self.hour,
            self.minute,
            self.second
        )
    }

    /// `9:05 AM` with `hour12`, otherwise `09:05`.
    #[must_use]
    pub fn format_clock(self, hour12: bool) -> String {
        if hour12 {
            let h = match self.hour % 12 {
                0 => 12,
                h => h,
            };
            let suffix = if self.hour < 12 { "AM" } else { "PM" };
            format!("{h}:{:02} {suffix}", self.minute)
        } else {
            format!("{:02}:{:02}", self.hour, self.minute)
        }
    }

    /// `Dec 18`.
    #[must_use]
    pub fn format_month_day(self) -> String {
        format!("{} {}", month_abbrev(self.month), self.day)
    }

    /// `Dec 18, 2026`.
    #[must_use]
    pub fn format_date(self) -> String {
        format!("{}, {}", self.format_month_day(), self.year)
    }

    /// `Friday, December 18, 2026`.
    #[must_use]
    pub fn format_long_date(self) -> String {
        format!(
            "{}, {} {}, {}",
            WEEKDAY_NAMES[self.weekday() as usize],
            month_name(self.month),
            self.day,
            self.year
        )
    }
}

/// Full English name of `month` (`1..=12`), or `""` when out of range.
#[must_use]
pub fn month_name(month: u8) -> &'static str {
    MONTH_NAMES
        .get(usize::from(month).wrapping_sub(1))
        .copied()
        .unwrap_or("")
}

/// Three-letter English abbreviation of `month` (`1..=12`), or `""` when out of range.
#[must_use]
pub fn month_abbrev(month: u8) -> &'static str {
    month_name(month).get(..3).unwrap_or("")
}

/// Three-letter English abbreviation of `weekday` (Sunday = 0), or `""` when out of range.
#[must_use]
pub fn weekday_abbrev(weekday: u8) -> &'static str {
    WEEKDAY_NAMES
        .get(usize::from(weekday))
        .and_then(|n| n.get(..3))
        .unwrap_or("")
}

/// Label for a past instant relative to now, both read in `zone`:
/// the clock time for today (in `zone`), `Yesterday`, the weekday within the last six days, the
/// month and day within the current year, otherwise the full date.
#[must_use]
pub fn format_relative_day(now_unix: i64, then_unix: i64, zone: &TimeZone, hour12: bool) -> String {
    let now = CivilDateTime::from_unix(now_unix, zone.offset_at(now_unix));
    let then = CivilDateTime::from_unix(then_unix, zone.offset_at(then_unix));
    let age_days = now.day_number() - then.day_number();
    match age_days {
        i64::MIN..=0 => then.format_clock(hour12),
        1 => "Yesterday".to_string(),
        2..=6 => WEEKDAY_NAMES[then.weekday() as usize].to_string(),
        _ if then.year == now.year => then.format_month_day(),
        _ => then.format_date(),
    }
}

/// Compact age such as `now`, `5m`, `3h`, `2d`, `6w`, `1y` for an elapsed `seconds`.
#[must_use]
pub fn format_age(seconds: i64) -> String {
    match seconds {
        i64::MIN..=59 => "now".to_string(),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86_399 => format!("{}h", seconds / 3600),
        86_400..=604_799 => format!("{}d", seconds / 86_400),
        604_800..=31_535_999 => format!("{}w", seconds / 604_800),
        _ => format!("{}y", seconds / 31_536_000),
    }
}

/// Formats a duration as `1h 05m`, `4m 07s` or `12s`.
#[must_use]
pub fn format_duration(seconds: i64) -> String {
    let s = seconds.max(0);
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, s % 3600 / 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

/// Minutes since midnight where the person is, `0..1440`: 8:30 in the morning is 510. The cards
/// that show a time of day take it, and [`SimpleDate::today`](crate::SimpleDate::today) is the day.
///
/// ```
/// assert!(rusty_gui::civil::minute_of_day() < 24 * 60);
/// ```
#[must_use]
pub fn minute_of_day() -> u16 {
    let now = unix_now();
    let here = now + i64::from(local_utc_offset(now));
    (here.rem_euclid(SECS_PER_DAY) / 60) as u16
}

/// Current Unix time in whole seconds (`0` if the clock is before 1970).
#[must_use]
pub fn unix_now() -> i64 {
    // `SystemTime::now` panics on wasm32-unknown-unknown, so the web host supplies it.
    #[cfg(target_arch = "wasm32")]
    {
        (crate::platform::portable::epoch_ms() / 1000.) as i64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    }
}

// ------------------------------------------------------------------------- time zones

#[derive(Debug, Clone, PartialEq, Eq)]
struct LocalType {
    offset: i32,
    dst: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleDay {
    /// `Mm.w.d`: month, week `1..=5` (5 = last) and weekday (Sunday = 0).
    Month(u8, u8, u8),
    /// `Jn`: day `1..=365` ignoring February 29.
    Julian(u16),
    /// `n`: zero-based day `0..=365` counting February 29.
    Zero(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    day: RuleDay,
    /// Seconds after local midnight (may be negative or exceed one day).
    time: i32,
}

/// A POSIX TZ rule such as `EST5EDT,M3.2.0,M11.1.0`, used beyond the last explicit
/// transition of a TZif file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PosixZone {
    std_offset: i32,
    dst: Option<(i32, Rule, Rule)>,
}

/// A time zone: UTC offsets as a function of the instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeZone {
    transitions: Vec<i64>,
    indices: Vec<u8>,
    types: Vec<LocalType>,
    footer: Option<PosixZone>,
}

impl TimeZone {
    /// A zone with a constant `offset_seconds` east of UTC.
    #[must_use]
    pub fn fixed(offset_seconds: i32) -> Self {
        Self {
            transitions: Vec::new(),
            indices: Vec::new(),
            types: vec![LocalType {
                offset: offset_seconds,
                dst: false,
            }],
            footer: None,
        }
    }

    /// Coordinated Universal Time.
    #[must_use]
    pub fn utc() -> Self {
        Self::fixed(0)
    }

    /// Parses the bytes of a TZif file (versions 1 to 4). Returns `None` when malformed.
    #[must_use]
    pub fn parse_tzif(bytes: &[u8]) -> Option<Self> {
        let first = Header::parse(bytes)?;
        let (header, wide, body) = if first.version >= b'2' {
            // Skip the legacy 32-bit block and read the 64-bit one.
            let at = first.data_len(4)?.checked_add(44)?;
            (Header::parse(bytes.get(at..)?)?, true, at + 44)
        } else {
            (first, false, 44)
        };
        if header.typecnt == 0 {
            return None;
        }
        let time_size = if wide { 8 } else { 4 };
        // The counts come from the file: check they fit in it before reserving memory.
        if header.data_len(time_size)? > bytes.len().checked_sub(body)? {
            return None;
        }
        let mut cur = Cursor { bytes, at: body };
        let mut transitions = Vec::with_capacity(header.timecnt);
        for _ in 0..header.timecnt {
            transitions.push(if wide {
                cur.i64()?
            } else {
                i64::from(cur.i32()?)
            });
        }
        let indices = cur.take(header.timecnt)?.to_vec();
        let mut types = Vec::with_capacity(header.typecnt);
        for _ in 0..header.typecnt {
            let offset = cur.i32()?;
            let dst = cur.take(1)?[0] != 0;
            cur.take(1)?; // abbreviation index
            types.push(LocalType { offset, dst });
        }
        if indices.iter().any(|&i| usize::from(i) >= types.len()) {
            return None;
        }
        cur.take(header.charcnt)?;
        cur.take(header.leapcnt * (time_size + 4))?;
        cur.take(header.isstdcnt)?;
        cur.take(header.isutcnt)?;
        let footer = if wide && header.version >= b'2' {
            let rest = bytes.get(cur.at..)?;
            let text = rest.strip_prefix(b"\n")?;
            let end = text.iter().position(|&b| b == b'\n')?;
            std::str::from_utf8(&text[..end])
                .ok()
                .filter(|s| !s.is_empty())
                .and_then(PosixZone::parse)
        } else {
            None
        };
        Some(Self {
            transitions,
            indices,
            types,
            footer,
        })
    }

    /// UTC offset in seconds east of UTC at the instant `unix_seconds`.
    #[must_use]
    pub fn offset_at(&self, unix_seconds: i64) -> i32 {
        match self.transitions.last() {
            Some(&last) if unix_seconds >= last => {
                if let Some(rule) = &self.footer {
                    return rule.offset_at(unix_seconds);
                }
                let i = usize::from(*self.indices.last().unwrap_or(&0));
                self.types.get(i).map_or(0, |t| t.offset)
            }
            Some(_) => {
                let n = self.transitions.partition_point(|&t| t <= unix_seconds);
                if n == 0 {
                    // Before the first transition: the first standard-time type.
                    self.types
                        .iter()
                        .find(|t| !t.dst)
                        .or(self.types.first())
                        .map_or(0, |t| t.offset)
                } else {
                    let i = usize::from(self.indices[n - 1]);
                    self.types.get(i).map_or(0, |t| t.offset)
                }
            }
            None => match &self.footer {
                Some(rule) => rule.offset_at(unix_seconds),
                None => self.types.first().map_or(0, |t| t.offset),
            },
        }
    }

    /// Breaks `unix_seconds` into civil time in this zone.
    #[must_use]
    pub fn civil(&self, unix_seconds: i64) -> CivilDateTime {
        CivilDateTime::from_unix(unix_seconds, self.offset_at(unix_seconds))
    }
}

struct Header {
    version: u8,
    isutcnt: usize,
    isstdcnt: usize,
    leapcnt: usize,
    timecnt: usize,
    typecnt: usize,
    charcnt: usize,
}

impl Header {
    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.get(..4)? != b"TZif" {
            return None;
        }
        let count = |i: usize| -> Option<usize> {
            let b = bytes.get(20 + i * 4..24 + i * 4)?;
            Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
        };
        Some(Self {
            version: *bytes.get(4)?,
            isutcnt: count(0)?,
            isstdcnt: count(1)?,
            leapcnt: count(2)?,
            timecnt: count(3)?,
            typecnt: count(4)?,
            charcnt: count(5)?,
        })
    }

    /// Bytes of data following the 44-byte header for `time_size`-byte transition times.
    fn data_len(&self, time_size: usize) -> Option<usize> {
        [
            self.timecnt.checked_mul(time_size + 1)?,
            self.typecnt.checked_mul(6)?,
            self.charcnt,
            self.leapcnt.checked_mul(time_size + 4)?,
            self.isstdcnt,
            self.isutcnt,
        ]
        .into_iter()
        .try_fold(0usize, usize::checked_add)
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.bytes.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(out)
    }
    fn i32(&mut self) -> Option<i32> {
        let b = self.take(4)?;
        Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i64(&mut self) -> Option<i64> {
        let b = self.take(8)?;
        Some(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

impl PosixZone {
    fn parse(text: &str) -> Option<Self> {
        let mut p = TzParser {
            s: text.as_bytes(),
            at: 0,
        };
        p.name()?;
        let std_offset = -p.offset()?;
        if p.done() {
            return Some(Self {
                std_offset,
                dst: None,
            });
        }
        p.name()?;
        let dst_offset = if matches!(p.peek(), Some(b',') | None) {
            std_offset + 3600
        } else {
            -p.offset()?
        };
        // Rules are mandatory in practice; without them DST cannot be evaluated.
        if p.peek() != Some(b',') {
            return Some(Self {
                std_offset,
                dst: None,
            });
        }
        p.at += 1;
        let start = p.rule()?;
        if p.peek() != Some(b',') {
            return None;
        }
        p.at += 1;
        let end = p.rule()?;
        Some(Self {
            std_offset,
            dst: Some((dst_offset, start, end)),
        })
    }

    fn offset_at(&self, unix: i64) -> i32 {
        let Some((dst_offset, start, end)) = &self.dst else {
            return self.std_offset;
        };
        let year = CivilDateTime::from_unix(unix, self.std_offset).year;
        // Start is given in standard time, end in daylight time.
        let begin = rule_instant(year, start, self.std_offset);
        let finish = rule_instant(year, end, *dst_offset);
        let in_dst = if begin <= finish {
            unix >= begin && unix < finish
        } else {
            unix >= begin || unix < finish
        };
        if in_dst { *dst_offset } else { self.std_offset }
    }
}

fn rule_instant(year: i32, rule: &Rule, local_offset: i32) -> i64 {
    let day = match rule.day {
        RuleDay::Month(m, week, wd) => {
            let first = days_from_civil(year, m, 1);
            let first_wd = (first + 4).rem_euclid(7);
            let mut day = first + (i64::from(wd) - first_wd).rem_euclid(7);
            day += i64::from(week.saturating_sub(1)) * 7;
            let last = first + i64::from(days_in_month(year, m)) - 1;
            while day > last {
                day -= 7;
            }
            day
        }
        RuleDay::Julian(n) => {
            let mut d = i64::from(n) - 1;
            if is_leap_year(year) && n >= 60 {
                d += 1;
            }
            days_from_civil(year, 1, 1) + d
        }
        RuleDay::Zero(n) => days_from_civil(year, 1, 1) + i64::from(n),
    };
    day * SECS_PER_DAY + i64::from(rule.time) - i64::from(local_offset)
}

struct TzParser<'a> {
    s: &'a [u8],
    at: usize,
}

impl TzParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }
    fn done(&self) -> bool {
        self.at >= self.s.len()
    }
    fn name(&mut self) -> Option<()> {
        if self.peek() == Some(b'<') {
            while self.peek()? != b'>' {
                self.at += 1;
            }
            self.at += 1;
            return Some(());
        }
        let start = self.at;
        while self.peek().is_some_and(|b| b.is_ascii_alphabetic()) {
            self.at += 1;
        }
        (self.at - start >= 3).then_some(())
    }
    fn number(&mut self) -> Option<i32> {
        let start = self.at;
        let mut v: i32 = 0;
        while let Some(d) = self.peek().filter(u8::is_ascii_digit) {
            v = v.checked_mul(10)?.checked_add(i32::from(d - b'0'))?;
            self.at += 1;
        }
        (self.at > start).then_some(v)
    }
    /// `[+-]hh[:mm[:ss]]` in seconds.
    fn offset(&mut self) -> Option<i32> {
        let sign = match self.peek()? {
            b'-' => {
                self.at += 1;
                -1
            }
            b'+' => {
                self.at += 1;
                1
            }
            _ => 1,
        };
        // POSIX allows up to 167 hours; anything larger would overflow the arithmetic.
        let hours = self.number()?;
        if hours > 167 {
            return None;
        }
        let mut total = hours * 3600;
        for unit in [60, 1] {
            if self.peek() == Some(b':') {
                self.at += 1;
                let part = self.number()?;
                if part > 59 {
                    return None;
                }
                total += part * unit;
            }
        }
        Some(sign * total)
    }
    fn rule(&mut self) -> Option<Rule> {
        let day = match self.peek()? {
            b'M' => {
                self.at += 1;
                let m = self.number()?;
                if self.peek()? != b'.' {
                    return None;
                }
                self.at += 1;
                let w = self.number()?;
                if self.peek()? != b'.' {
                    return None;
                }
                self.at += 1;
                let d = self.number()?;
                if !(1..=12).contains(&m) || !(1..=5).contains(&w) || !(0..=6).contains(&d) {
                    return None;
                }
                RuleDay::Month(m as u8, w as u8, d as u8)
            }
            b'J' => {
                self.at += 1;
                let n = self.number()?;
                if !(1..=365).contains(&n) {
                    return None;
                }
                RuleDay::Julian(n as u16)
            }
            _ => {
                let n = self.number()?;
                if !(0..=365).contains(&n) {
                    return None;
                }
                RuleDay::Zero(n as u16)
            }
        };
        let time = if self.peek() == Some(b'/') {
            self.at += 1;
            self.offset()?
        } else {
            7200
        };
        Some(Rule { day, time })
    }
}

static LOCAL_ZONE: OnceLock<TimeZone> = OnceLock::new();

/// The machine's zone, read once per process: `/etc/localtime`, on Windows the zone of the
/// system's settings. Falls back to UTC when there is none.
#[must_use]
pub fn local_time_zone() -> &'static TimeZone {
    LOCAL_ZONE.get_or_init(|| {
        #[cfg(windows)]
        let zone = windows::local();
        #[cfg(not(windows))]
        let zone = std::fs::read("/etc/localtime")
            .ok()
            .and_then(|bytes| TimeZone::parse_tzif(&bytes));
        zone.unwrap_or_else(TimeZone::utc)
    })
}

/// Local UTC offset in seconds east of UTC at `unix_seconds`; see [`local_time_zone`].
#[must_use]
pub fn local_utc_offset(unix_seconds: i64) -> i32 {
    local_time_zone().offset_at(unix_seconds)
}

/// Local UTC offset right now; see [`local_utc_offset`].
#[must_use]
pub fn local_utc_offset_now() -> i32 {
    local_utc_offset(unix_now())
}

/// Formats an offset as `+05:30` / `-08:00` / `+00:00`.
#[must_use]
pub fn format_utc_offset(offset_seconds: i32) -> String {
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    format!("{sign}{:02}:{:02}", abs / 3600, abs % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_larger_than_the_file_are_rejected() {
        let mut header = b"TZif".to_vec();
        header.resize(20, 0);
        for count in [0, 0, 0, u32::MAX, 1, 0u32] {
            header.extend_from_slice(&count.to_be_bytes());
        }
        assert!(TimeZone::parse_tzif(&header).is_none());
    }

    #[test]
    fn oversized_footer_offsets_are_rejected() {
        for footer in ["XXX2000000", "XXX1:2000000000", "XXX-600000YYY"] {
            assert!(PosixZone::parse(footer).is_none(), "{footer}");
        }
        assert!(PosixZone::parse("XXX167YYY").is_some());
    }
}
