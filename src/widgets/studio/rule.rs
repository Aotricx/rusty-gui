use crate::{
    SimpleDate,
    civil::{civil_from_days, days_from_civil},
};

/// Unit in which to advance the original date.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    /// Only the start.
    #[default]
    Never,
    /// Every N days.
    Daily,
    /// On selected weekdays of every Nth week.
    Weekly,
    /// On the same day of the month, clamped to its last day.
    Monthly,
    /// On the same ordinal weekday. Skip months without a fifth occurrence.
    MonthlyWeekday,
    /// On the anniversary, with February 28 in common years for a leap day.
    Yearly,
}
/// Inclusive stopping condition.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RepeatEnd {
    /// Continue until the representable date range ends.
    #[default]
    Never,
    /// Include events through this date.
    Until(SimpleDate),
    /// Stop after this many events including the first one.
    After(u32),
}
/// A recurrence on local calendar dates. Store with the event's start date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepeatRule {
    /// Recurrence unit.
    pub frequency: Frequency,
    /// Units between occurrences or active weeks. Zero behaves as one.
    pub interval: u32,
    /// Weekly selections from Monday through Sunday. Empty means the starting weekday.
    pub days: [bool; 7],
    /// First weekday of the week, Sunday at zero, saved independently of the viewing locale.
    pub week_start: u8,
    /// When to stop.
    pub end: RepeatEnd,
}
impl Default for RepeatRule {
    fn default() -> Self {
        Self {
            frequency: Frequency::Never,
            interval: 1,
            days: [false; 7],
            week_start: crate::locale::current().first_weekday(),
            end: RepeatEnd::Never,
        }
    }
}
impl RepeatRule {
    /// Dates on or after the start. The application resolves each local time and zone,
    /// including any skipped or repeated hours. No fixed number of seconds is added.
    pub fn dates(self, start: SimpleDate) -> impl Iterator<Item = SimpleDate> {
        let valid = SimpleDate::new(start.year, start.month, start.day).is_some();
        let origin = days_from_civil(start.year, start.month, start.day);
        let step = i64::from(self.interval.max(1));
        let offset = (start.weekday() + 7 - self.week_start % 7) % 7;
        let mut n = 0i64;
        let mut emitted = 0;
        let limit = days_from_civil(9999, 12, 31);
        let last = match self.end {
            RepeatEnd::Until(d) => d,
            _ => SimpleDate {
                year: 9999,
                month: 12,
                day: 31,
            },
        };
        std::iter::from_fn(move || {
            loop {
                if !valid || matches!(self.end,RepeatEnd::After(total) if emitted>=total) {
                    return None;
                }
                let index = n;
                n += 1;
                let date = match self.frequency {
                    Frequency::Never if index == 0 => start,
                    Frequency::Never => return None,
                    Frequency::Daily | Frequency::Weekly => {
                        let day = if self.frequency == Frequency::Weekly {
                            let weekday = (index % 7 + self.week_start as i64 + 6) % 7;
                            let day =
                                origin - i64::from(offset) + (index / 7) * step * 7 + index % 7;
                            if day > limit {
                                return None;
                            }
                            if day < origin
                                || if self.days.contains(&true) {
                                    !self.days[weekday as usize]
                                } else {
                                    index % 7 != i64::from(offset)
                                }
                            {
                                continue;
                            }
                            day
                        } else {
                            origin + index * step
                        };
                        if day > limit {
                            return None;
                        }
                        let (y, m, d) = civil_from_days(day);
                        SimpleDate::new(y, m, d)?
                    }
                    Frequency::Monthly | Frequency::MonthlyWeekday | Frequency::Yearly => {
                        let months = index
                            * step
                            * if self.frequency == Frequency::Yearly {
                                12
                            } else {
                                1
                            };
                        if months
                            > i64::from((9999 - start.year) * 12 + 12 - i32::from(start.month))
                        {
                            return None;
                        }
                        let mut d = start.add_months(months as i32);
                        if self.frequency == Frequency::MonthlyWeekday {
                            d.day = 1;
                            d.day +=
                                (start.day - 1) / 7 * 7 + (start.weekday() + 7 - d.weekday()) % 7;
                            if d.day > SimpleDate::days_in_month(d.year, d.month) {
                                continue;
                            }
                        }
                        d
                    }
                };
                if date > last {
                    return None;
                }
                emitted += 1;
                return Some(date);
            }
        })
        .fuse()
    }
}
