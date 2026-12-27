//! The zone of a Windows computer. There is no TZif file: the system gives the rules of one year
//! at a time.

use super::{PosixZone, Rule, RuleDay, SECS_PER_DAY, TimeZone, days_from_civil};

/// `SYSTEMTIME`. In a rule without a year, `day` counts the weekdays of the month and 5 is the
/// last one.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct SystemTime {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

/// `TIME_ZONE_INFORMATION`: minutes west of UTC, and the dates when each part of a year begins.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct YearRules {
    bias: i32,
    standard_name: [u16; 32],
    standard_date: SystemTime,
    standard_bias: i32,
    daylight_name: [u16; 32],
    daylight_date: SystemTime,
    daylight_bias: i32,
}

fn rule(year: i32, at: &SystemTime) -> Option<Rule> {
    let (month, day) = (u8::try_from(at.month).ok()?, u8::try_from(at.day).ok()?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || at.weekday > 6 {
        return None;
    }
    let day = if at.year == 0 {
        RuleDay::Month(month, day.min(5), at.weekday as u8)
    } else {
        let days = days_from_civil(year, month, day) - days_from_civil(year, 1, 1);
        RuleDay::Zero(u16::try_from(days).ok()?)
    };
    // "23:59:59.999" is how some rules write the end of the day.
    let second = i32::from(at.second) + i32::from(at.millis >= 500);
    let time = i32::from(at.hour) * 3600 + i32::from(at.minute) * 60 + second;
    Some(Rule { day, time })
}

impl YearRules {
    fn zone(&self, year: i32) -> PosixZone {
        let east = |extra: i32| -self.bias.saturating_add(extra).saturating_mul(60);
        let dates = rule(year, &self.daylight_date).zip(rule(year, &self.standard_date));
        match dates {
            Some((start, end)) => PosixZone {
                std_offset: east(self.standard_bias),
                dst: Some((east(self.daylight_bias), start, end)),
            },
            None => PosixZone {
                std_offset: east(0),
                dst: None,
            },
        }
    }
}

/// The zone whose rules `of` tells for each year of `years`.
fn from_years(
    years: std::ops::RangeInclusive<i32>,
    of: impl Fn(i32) -> Option<YearRules>,
) -> Option<TimeZone> {
    let zones = years.filter_map(|year| Some((year, of(year)?.zone(year))));
    TimeZone::from_yearly(zones)
}

impl TimeZone {
    fn from_yearly(years: impl Iterator<Item = (i32, PosixZone)>) -> Option<Self> {
        let mut zone: Option<Self> = None;
        for (year, rules) in years {
            let first = days_from_civil(year, 1, 1) * SECS_PER_DAY - i64::from(rules.std_offset);
            let mut moments = vec![first];
            if let Some((summer, start, end)) = &rules.dst {
                moments.push(super::rule_instant(year, start, rules.std_offset));
                moments.push(super::rule_instant(year, end, *summer));
                moments.sort_unstable();
            }
            for at in moments {
                let offset = rules.offset_at(at);
                let dst = offset != rules.std_offset;
                let zone = zone.get_or_insert_with(|| Self::fixed(rules.std_offset));
                if zone.offset_at(at) == offset {
                    continue;
                }
                let known = zone.types.iter().position(|t| t.offset == offset);
                let index = known.unwrap_or(zone.types.len());
                if known.is_none() {
                    zone.types.push(super::LocalType { offset, dst });
                }
                zone.transitions.push(at);
                zone.indices.push(u8::try_from(index).ok()?);
            }
        }
        zone
    }
}

/// `DYNAMIC_TIME_ZONE_INFORMATION`: the zone set on this computer.
#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Setting {
    rules: YearRules,
    key: [u16; 128],
    no_daylight_time: u8,
}

#[cfg(windows)]
#[allow(unsafe_code)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDynamicTimeZoneInformation(out: *mut Setting) -> u32;
    fn GetTimeZoneInformationForYear(year: u16, zone: *const Setting, out: *mut YearRules) -> i32;
}

#[cfg(windows)]
#[allow(unsafe_code)]
impl Setting {
    pub(super) fn read() -> Option<Self> {
        let mut now = Self {
            rules: YearRules::default(),
            key: [0; 128],
            no_daylight_time: 0,
        };
        // SAFETY: `now` has the system's layout and is valid for the call.
        (unsafe { GetDynamicTimeZoneInformation(&mut now) } != u32::MAX).then_some(now)
    }

    /// What Windows calls the zone in every language, such as `W. Europe Standard Time`.
    pub(super) fn key(&self) -> &[u16] {
        let end = self.key.iter().position(|unit| *unit == 0);
        &self.key[..end.unwrap_or(self.key.len())]
    }

    /// Whether the person switched the change of the clocks off.
    pub(super) fn without_daylight_time(&self) -> bool {
        self.no_daylight_time != 0
    }

    pub(super) fn zone(&self) -> Option<TimeZone> {
        if self.without_daylight_time() {
            let offset = self.rules.bias.saturating_mul(-60);
            return Some(TimeZone::fixed(offset));
        }
        from_years(1980..=2099, |year| {
            let mut rules = YearRules::default();
            // SAFETY: both have the system's layout and are valid for the call.
            let ok = unsafe {
                GetTimeZoneInformationForYear(u16::try_from(year).ok()?, self, &mut rules)
            };
            (ok != 0).then_some(rules)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(month: u16, day: u16, hour: u16) -> SystemTime {
        SystemTime {
            month,
            day,
            hour,
            ..SystemTime::default()
        }
    }

    #[test]
    fn the_clocks_change_on_the_days_of_each_year() {
        // New York before and after its rules changed in 2007.
        let zone = from_years(2006..=2030, |year| {
            let (spring, autumn) = if year < 2007 {
                (date(4, 1, 2), date(10, 5, 2))
            } else {
                (date(3, 2, 2), date(11, 1, 2))
            };
            Some(YearRules {
                bias: 300,
                daylight_bias: -60,
                daylight_date: spring,
                standard_date: autumn,
                ..YearRules::default()
            })
        })
        .unwrap();
        for (at, hours) in [
            (1_143_961_199, -5), // 2006-04-02 01:59:59
            (1_143_961_200, -4),
            (1_173_596_399, -5), // 2007-03-11 01:59:59
            (1_173_596_400, -4),
            (1_793_512_799, -4), // 2026-11-01 01:59:59
            (1_793_512_800, -5),
        ] {
            assert_eq!(zone.offset_at(at), hours * 3600, "{at}");
        }
    }

    #[test]
    fn summer_goes_over_the_new_year_in_the_south() {
        let zone = from_years(2024..=2027, |_| {
            Some(YearRules {
                bias: -600,
                daylight_bias: -60,
                daylight_date: date(10, 1, 2),
                standard_date: date(4, 1, 3),
                ..YearRules::default()
            })
        })
        .unwrap();
        for (at, hours) in [
            (1_767_225_600, 11), // 2026-01-01
            (1_775_318_399, 11), // 2026-04-05 02:59:59
            (1_775_318_400, 10),
            (1_791_043_200, 11), // 2026-10-04 03:00
            (1_798_761_600, 11), // 2027-01-01
        ] {
            assert_eq!(zone.offset_at(at), hours * 3600, "{at}");
        }
    }

    #[test]
    fn a_zone_without_summer_time_stays_the_same() {
        let rules = YearRules {
            bias: -345,
            ..YearRules::default()
        };
        let zone = from_years(2020..=2030, |_| Some(rules)).unwrap();
        assert_eq!(zone.offset_at(1_800_000_000), 345 * 60);
        assert!(zone.transitions.is_empty());
    }
}
