//! Dates and times the way this computer's owner writes them.
//!
//! The words stay English, as the rest of an English application does. Their order, the
//! punctuation, the 12 or 24-hour clock, the first day of the week follow
//! the region chosen in the system settings, like every other application there:
//!
//! | Region | [`Formats::date`] | [`Formats::numeric_date`] | [`Formats::time`] |
//! |---|---|---|---|
//! | United States | Jan 3, 2026 | 1/3/2026 | 2:05 PM |
//! | United Kingdom | 3 Jan 2026 | 03/01/2026 | 14:05 |
//! | Germany | 3. Jan 2026 | 3.1.2026 | 14:05 |
//!
//! Call [`follow_system`] once at startup. Without it [`current`] is United States English on
//! every computer, which keeps tests and pictures the same everywhere. A test for another region
//! uses [`scoped`]. Native windows repaint when the setting changes. A widget that keeps
//! formatted text compares [`revision`] and builds it again.
//!
//! ```
//! use rusty_gui::{civil::CivilDateTime, locale::{self, Formats}};
//! let at = CivilDateTime::from_unix(1_767_448_800, 0);
//! assert_eq!(locale::current().date(at), "Jan 3, 2026");
//! assert_eq!(Formats::for_tag("en-GB").full_date(at), "Saturday, 3 January 2026");
//! ```
mod pattern;
mod region;

use crate::civil::{CivilDateTime, MONTH_NAMES};
use crate::widgets::SimpleDate;
use pattern::{Part, Pattern};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

/// Patterns of the spelled dates, in the order of the [`Formats`] fields.
type Spelled = [&'static str; 8];
const MONTH_FIRST: Spelled = [
    "MMM d",
    "MMM d, y",
    "MMMM d",
    "MMMM d, y",
    "EEE, MMM d",
    "EEEE, MMMM d",
    "EEEE, MMMM d, y",
    "MMMM y",
];
const DAY_FIRST: Spelled = [
    "d MMM",
    "d MMM y",
    "d MMMM",
    "d MMMM y",
    "EEE, d MMM",
    "EEEE, d MMMM",
    "EEEE, d MMMM y",
    "MMMM y",
];
const DAY_POINT: Spelled = [
    "d. MMM",
    "d. MMM y",
    "d. MMMM",
    "d. MMMM y",
    "EEE d. MMM",
    "EEEE, d. MMMM",
    "EEEE, d. MMMM y",
    "MMMM y",
];

impl From<SimpleDate> for CivilDateTime {
    /// Midnight at the start of the day.
    fn from(d: SimpleDate) -> Self {
        Self {
            year: d.year,
            month: d.month,
            day: d.day,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }
}

/// How one region writes dates and times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formats {
    pub(crate) separators: [char; 2],
    numeric: Pattern,
    month_day: Pattern,
    date: Pattern,
    long_month_day: Pattern,
    long_date: Pattern,
    weekday_month_day: Pattern,
    long_weekday_month_day: Pattern,
    full_date: Pattern,
    month_year: Pattern,
    time: Pattern,
    periods: [String; 2],
    first_weekday: u8,
    fahrenheit: bool,
}

impl Default for Formats {
    /// United States English.
    fn default() -> Self {
        region::formats("US")
    }
}

impl Formats {
    /// The formats of a language and region tag such as `en-GB`, `de_DE.UTF-8` or
    /// `en_US@rg=gbzzzz`. A tag without a known region gives United States English.
    ///
    /// ```
    /// use rusty_gui::locale::Formats;
    /// assert_eq!(Formats::for_tag("de-DE").time(14, 5), "14:05");
    /// ```
    #[must_use]
    pub fn for_tag(tag: &str) -> Self {
        region::of(tag).map_or_else(Self::default, |r| region::formats(&r))
    }

    fn from_patterns(numeric: &str, spelled: Spelled, time: &str) -> Self {
        // The tables hold valid patterns (`every_region_has_complete_patterns`).
        let part = |text: &str| Pattern::parse(text).unwrap_or(Pattern(Vec::new()));
        let [a, b, c, d, e, f, g, h] = spelled.map(part);
        Self {
            numeric: part(numeric),
            separators: [',', '.'],
            month_day: a,
            date: b,
            long_month_day: c,
            long_date: d,
            weekday_month_day: e,
            long_weekday_month_day: f,
            full_date: g,
            month_year: h,
            time: part(time),
            periods: ["AM".into(), "PM".into()],
            first_weekday: 0,
            fahrenheit: false,
        }
    }

    /// Whether forecasts default to Fahrenheit in this region.
    pub fn uses_fahrenheit(&self) -> bool {
        self.fahrenheit
    }

    /// The same region with a 12 or 24-hour clock.
    #[must_use]
    pub fn with_hour12(mut self, hour12: bool) -> Self {
        if hour12 != self.hour12() {
            let text = if hour12 { "h:mm a" } else { "HH:mm" };
            if let Some(time) = Pattern::parse(text) {
                self.time = time;
            }
        }
        self
    }

    /// The same region with weeks that begin on `weekday` (Sunday = 0).
    #[must_use]
    pub fn with_first_weekday(mut self, weekday: u8) -> Self {
        self.first_weekday = weekday % 7;
        self
    }

    // The setters below take what a system reports, and keep the region's own value when it is
    // not usable.
    #[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
    pub(crate) fn set_numeric(&mut self, text: &str) {
        if let Some(p) = Pattern::parse(text).filter(Pattern::is_numeric_date) {
            self.numeric = p;
        }
    }
    #[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
    pub(crate) fn set_time(&mut self, text: &str) {
        if let Some(p) = Pattern::parse(text).filter(Pattern::is_time) {
            self.time = p;
        }
    }
    /// The eight spelled patterns, in the order of [`MONTH_FIRST`].
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    pub(crate) fn set_spelled(&mut self, text: &[String]) {
        let fields = [
            &mut self.month_day,
            &mut self.date,
            &mut self.long_month_day,
            &mut self.long_date,
            &mut self.weekday_month_day,
            &mut self.long_weekday_month_day,
            &mut self.full_date,
            &mut self.month_year,
        ];
        for (field, text) in fields.into_iter().zip(text) {
            if let Some(p) = Pattern::parse(text)
                .filter(|p| p.has(|p| matches!(p, Part::MonthName { .. } | Part::Month { .. })))
            {
                *field = p;
            }
        }
    }
    #[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
    pub(crate) fn set_periods(&mut self, am: &str, pm: &str) {
        // English words only, like the rest of the text.
        let plain = |v: &str| {
            v.len() <= 4
                && v.to_ascii_lowercase().replace('.', "").len() == 2
                && v.to_ascii_lowercase().ends_with(['m', '.'])
        };
        if plain(am) && plain(pm) {
            self.periods = [am.into(), pm.into()];
        }
    }
    /// Whether times use AM and PM.
    #[must_use]
    pub fn hour12(&self) -> bool {
        self.time.has(|p| *p == Part::Period)
    }

    /// The day a week begins on, Sunday = 0.
    #[must_use]
    pub fn first_weekday(&self) -> u8 {
        self.first_weekday
    }

    /// The weekdays from the first of the week to the last, Sunday = 0.
    #[must_use]
    pub fn week(&self) -> [u8; 7] {
        std::array::from_fn(|i| (self.first_weekday + i as u8) % 7)
    }

    /// The column of `weekday` in a week, `0..=6`.
    #[must_use]
    pub fn week_column(&self, weekday: u8) -> u8 {
        (weekday % 7 + 7 - self.first_weekday) % 7
    }

    /// `2:05 PM` or `14:05`.
    #[must_use]
    pub fn time(&self, hour: u8, minute: u8) -> String {
        let at = CivilDateTime {
            year: 2000,
            month: 1,
            day: 1,
            hour: hour % 24,
            minute: minute.min(59),
            second: 0,
        };
        self.time.format(at, &self.periods)
    }

    /// The time of `at`: `2:05 PM` or `14:05`.
    #[must_use]
    pub fn clock(&self, at: CivilDateTime) -> String {
        self.time.format(at, &self.periods)
    }

    /// A time given as minutes after midnight. `1440` is midnight again.
    #[must_use]
    pub fn minutes(&self, minutes: u16) -> String {
        self.time((minutes / 60 % 24) as u8, (minutes % 60) as u8)
    }

    /// A full hour for the edge of a day view: `2 PM` or `14:00`.
    #[must_use]
    pub fn hour(&self, hour: u8) -> String {
        if !self.hour12() {
            return self.time(hour, 0);
        }
        let period = &self.periods[usize::from(hour % 24 >= 12)];
        let hour = match hour % 12 {
            0 => 12,
            hour => hour,
        };
        format!("{hour} {period}")
    }

    /// `2:05–3:30 PM`, `11:30 AM–1:00 PM` or `14:05–15:30`, from minutes after midnight.
    #[must_use]
    pub fn time_range(&self, start: u16, end: u16) -> String {
        let (from, to) = (self.minutes(start), self.minutes(end));
        let same_half = start / 720 % 2 == end / 720 % 2 && start <= end;
        let period = &self.periods[usize::from(start / 720 % 2 == 1)];
        match from.strip_suffix(period.as_str()) {
            Some(short) if self.hour12() && same_half => format!("{}–{to}", short.trim_end()),
            _ => format!("{from}–{to}"),
        }
    }

    fn day(&self, pattern: &Pattern, at: CivilDateTime) -> String {
        pattern.format(at, &self.periods)
    }

    /// `1/3/2026`, `03/01/2026` or `3.1.2026`. [`Formats::parse_date`] reads it back.
    #[must_use]
    pub fn numeric_date(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.numeric, at.into())
    }
    /// `Jan 3` or `3 Jan`.
    #[must_use]
    pub fn month_day(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.month_day, at.into())
    }
    /// `Jan 3, 2026` or `3 Jan 2026`.
    #[must_use]
    pub fn date(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.date, at.into())
    }
    /// `January 3` or `3 January`.
    #[must_use]
    pub fn long_month_day(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.long_month_day, at.into())
    }
    /// `January 3, 2026` or `3 January 2026`.
    #[must_use]
    pub fn long_date(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.long_date, at.into())
    }
    /// `Sat, Jan 3` or `Sat 3 Jan`.
    #[must_use]
    pub fn weekday_month_day(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.weekday_month_day, at.into())
    }
    /// `Saturday, January 3` or `Saturday 3 January`.
    #[must_use]
    pub fn long_weekday_month_day(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.long_weekday_month_day, at.into())
    }
    /// `Saturday, January 3, 2026` or `Saturday, 3 January 2026`.
    #[must_use]
    pub fn full_date(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.full_date, at.into())
    }
    /// `January 2026`.
    #[must_use]
    pub fn month_year(&self, at: impl Into<CivilDateTime>) -> String {
        self.day(&self.month_year, at.into())
    }
    /// [`Formats::month_day`] in the year of `now`, otherwise [`Formats::date`].
    #[must_use]
    pub fn short_date(&self, at: impl Into<CivilDateTime>, now: CivilDateTime) -> String {
        let at = at.into();
        if at.year == now.year {
            self.month_day(at)
        } else {
            self.date(at)
        }
    }
    /// `Jan 3, 2026, 2:05 PM` or `3 Jan 2026, 14:05`.
    #[must_use]
    pub fn date_time(&self, at: CivilDateTime) -> String {
        format!("{}, {}", self.date(at), self.clock(at))
    }

    /// How to type a date, for a placeholder: `MM/DD/YYYY` or `DD.MM.YYYY`.
    #[must_use]
    pub fn date_hint(&self) -> String {
        let mut out = String::with_capacity(12);
        for part in &self.numeric.0 {
            match part {
                Part::Day { .. } => out.push_str("DD"),
                Part::Month { .. } => out.push_str("MM"),
                Part::Year => out.push_str("YYYY"),
                Part::Text(c) => out.push(*c),
                _ => {}
            }
        }
        out
    }

    /// Reads a date a person typed: the region's own numeric form, `2026-01-03`, or a spelled
    /// one such as `Jan 3, 2026`. The year has four digits, because a shorter one is usually a
    /// date that is still being typed.
    ///
    /// ```
    /// use rusty_gui::{SimpleDate, locale::Formats};
    /// let third = SimpleDate::new(2026, 1, 3);
    /// assert_eq!(Formats::for_tag("en-US").parse_date("1/3/2026"), third);
    /// assert_eq!(Formats::for_tag("en-GB").parse_date("3/1/2026"), third);
    /// ```
    #[must_use]
    pub fn parse_date(&self, text: &str) -> Option<SimpleDate> {
        let text = text.trim();
        if text.len() > 64 || !text.is_ascii() {
            return None;
        }
        let words: Vec<&str> = text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let number = |w: &str, most: usize| {
            (w.len() <= most && w.bytes().all(|b| b.is_ascii_digit()))
                .then(|| w.parse::<u16>().ok())
                .flatten()
        };
        let year = |w: &str| number(w, 4).filter(|_| w.len() == 4);
        if words.iter().any(|w| w.as_bytes()[0].is_ascii_alphabetic()) {
            let (mut y, mut m, mut d) = (None, None, None);
            for word in words {
                if let Some(value) = year(word) {
                    if y.replace(value).is_some() {
                        return None;
                    }
                } else if let Some(value) = number(word, 2) {
                    if d.replace(value).is_some() {
                        return None;
                    }
                } else if let Some(value) = named(&MONTH_NAMES, word) {
                    if m.replace(value + 1).is_some() {
                        return None;
                    }
                } else {
                    named(&crate::civil::WEEKDAY_NAMES, word)?;
                }
            }
            return SimpleDate::new(y?.into(), m? as u8, d? as u8);
        }
        let [a, b, c] = words.as_slice() else {
            return None;
        };
        let (y, m, d) = if a.len() == 4 {
            (a, b, c)
        } else {
            let fields: Vec<&Part> = self
                .numeric
                .0
                .iter()
                .filter(|p| !matches!(p, Part::Text(_)))
                .collect();
            // A region that puts the year first still writes it last with a day-first date.
            let month_first = fields.iter().position(|p| matches!(p, Part::Month { .. }))
                < fields.iter().position(|p| matches!(p, Part::Day { .. }))
                && fields.last().is_some_and(|p| **p == Part::Year);
            if month_first { (c, a, b) } else { (c, b, a) }
        };
        SimpleDate::new(
            year(y)?.into(),
            u8::try_from(number(m, 2)?).ok()?,
            u8::try_from(number(d, 2)?).ok()?,
        )
    }

    /// Reads a time a person typed as `(hour, minute)`: `2:05 PM`, `2pm`, `14:05`, `14.05` or
    /// `1405`. Without AM or PM it is a 24-hour time in every region.
    #[must_use]
    pub fn parse_time(text: &str) -> Option<(u8, u8)> {
        let text = text.trim().to_ascii_lowercase().replace('\u{a0}', " ");
        if text.len() > 16 {
            return None;
        }
        let split = text
            .find(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(text.len());
        let (digits, period) = text.split_at_checked(split)?;
        let afternoon = match period.replace('.', "").trim() {
            "" => None,
            "a" | "am" => Some(false),
            "p" | "pm" => Some(true),
            _ => return None,
        };
        let digits = digits.trim();
        let two = |v: &str| {
            ((1..=2).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit()))
                .then(|| v.parse::<u8>().ok())
                .flatten()
        };
        let (hour, minute) = if let Some((hour, minute)) = digits.split_once([':', '.']) {
            (two(hour)?, two(minute).filter(|_| minute.len() == 2)?)
        } else if digits.len() >= 3 && digits.is_ascii() {
            let (hour, minute) = digits.split_at_checked(digits.len() - 2)?;
            (two(hour)?, two(minute)?)
        } else {
            (two(digits)?, 0)
        };
        let hour = match afternoon {
            None => hour,
            Some(_) if !(1..=12).contains(&hour) => return None,
            Some(late) => hour % 12 + if late { 12 } else { 0 },
        };
        (hour < 24 && minute < 60).then_some((hour, minute))
    }
}

/// The index of the name that `word` is or shortens to three or more letters.
fn named(names: &[&str], word: &str) -> Option<u16> {
    names
        .iter()
        .position(|n| {
            word.len() >= 3
                && n.get(..word.len())
                    .is_some_and(|n| n.eq_ignore_ascii_case(word))
        })
        .map(|i| i as u16)
}

/// The region of a tag, for the system readers.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn region_of(tag: &str) -> Option<String> {
    region::of(tag)
}

static CURRENT: OnceLock<RwLock<Arc<Formats>>> = OnceLock::new();
static REVISION: AtomicU64 = AtomicU64::new(0);
static FOLLOWING: AtomicBool = AtomicBool::new(false);
thread_local! {
    static SCOPED: RefCell<Vec<Arc<Formats>>> = const { RefCell::new(Vec::new()) };
    /// Changes of this thread alone, so a test does not disturb the others.
    static SCOPES: Cell<u64> = const { Cell::new(0) };
}

fn shared() -> &'static RwLock<Arc<Formats>> {
    CURRENT.get_or_init(|| RwLock::new(Arc::new(Formats::default())))
}

/// The formats to use now. Cheap enough to call for every label of every frame.
#[must_use]
pub fn current() -> Arc<Formats> {
    SCOPED
        .with_borrow(|s| s.last().cloned())
        .unwrap_or_else(|| shared().read().unwrap_or_else(|e| e.into_inner()).clone())
}

/// Counts the changes of [`current`]. Text built under another number is out of date.
#[must_use]
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire) + SCOPES.get()
}

/// Replaces the formats of the whole process and repaints the native windows. Returns whether
/// anything changed.
pub fn set_current(formats: Formats) -> bool {
    {
        let mut now = shared().write().unwrap_or_else(|e| e.into_inner());
        if **now == formats {
            return false;
        }
        *now = Arc::new(formats);
    }
    REVISION.fetch_add(1, Ordering::AcqRel);
    crate::platform::wake::wake_native_windows();
    true
}

/// Reads the owner's settings now and again whenever they change. Call it once at startup.
///
/// macOS reads the region, the clock, the first day of the week and a custom date format from
/// the system settings, Windows from its regional settings, and Linux takes the region of
/// `LC_ALL`, `LC_TIME` or `LANG`. GNOME tells the clock chosen in its settings a moment later.
pub fn follow_system() {
    if !FOLLOWING.swap(true, Ordering::AcqRel) {
        crate::platform::locale::observe();
    }
    refresh();
}

/// Reads the settings again, for a system that did not announce a change. Does nothing before
/// [`follow_system`]. Returns whether anything changed.
pub fn refresh() -> bool {
    FOLLOWING.load(Ordering::Acquire) && crate::platform::locale::read().is_some_and(set_current)
}

/// Uses `formats` on this thread until the guard is dropped, for a test of another region.
#[must_use = "the formats apply until the guard is dropped"]
pub fn scoped(formats: Formats) -> Scope {
    SCOPED.with_borrow_mut(|s| s.push(Arc::new(formats)));
    SCOPES.set(SCOPES.get() + 1);
    Scope(std::marker::PhantomData)
}

/// Restores the previous formats of this thread when dropped. See [`scoped`].
#[derive(Debug)]
pub struct Scope(std::marker::PhantomData<*const ()>);

impl Drop for Scope {
    fn drop(&mut self) {
        SCOPED.with_borrow_mut(|s| s.pop());
        SCOPES.set(SCOPES.get() + 1);
    }
}

#[cfg(test)]
#[path = "locale/tests.rs"]
mod tests;
