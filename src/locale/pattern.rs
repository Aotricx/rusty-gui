//! The date and time patterns of the Unicode locale data, such as `EEE, MMM d`.
use crate::civil::{CivilDateTime, MONTH_NAMES, WEEKDAY_NAMES, month_abbrev, weekday_abbrev};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Day { pad: bool },
    Month { pad: bool },
    MonthName { long: bool },
    Year,
    Weekday { long: bool },
    Hour { pad: bool, hour12: bool },
    Minute,
    Period,
    Text(char),
}

/// A compiled pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pattern(pub(super) Vec<Part>);

impl Pattern {
    /// Compiles `text`. `None` when it has a field that English dates here do not use, so that the
    /// caller keeps its own pattern.
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || text.len() > 64 {
            return None;
        }
        let mut parts = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\'' {
                // Quoted text; two quotes in a row are one quote.
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    parts.push(Part::Text('\''));
                    continue;
                }
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    parts.push(Part::Text(c));
                }
                continue;
            }
            if !c.is_ascii_alphabetic() {
                // Thin and hard spaces are not in every font.
                let c = if c.is_whitespace() { ' ' } else { c };
                if !matches!(c, '\u{200e}' | '\u{200f}' | '\u{61c}') {
                    parts.push(Part::Text(c));
                }
                continue;
            }
            let mut width = 1;
            while chars.next_if_eq(&c).is_some() {
                width += 1;
            }
            parts.push(match (c, width) {
                ('d', 1 | 2) => Part::Day { pad: width == 2 },
                ('M' | 'L', 1 | 2) => Part::Month { pad: width == 2 },
                ('M' | 'L', 3 | 4) => Part::MonthName { long: width == 4 },
                ('y', _) => Part::Year,
                ('E' | 'c', 1..=4) => Part::Weekday { long: width == 4 },
                ('H' | 'h', 1 | 2) => Part::Hour {
                    pad: width == 2,
                    hour12: c == 'h',
                },
                ('m', _) => Part::Minute,
                ('a' | 'b', _) => Part::Period,
                _ => return None,
            });
        }
        Some(Self(parts))
    }

    pub(super) fn has(&self, test: impl Fn(&Part) -> bool) -> bool {
        self.0.iter().any(test)
    }

    /// Whether this is a day, a month number and a year, each once.
    pub(super) fn is_numeric_date(&self) -> bool {
        let count = |test: fn(&Part) -> bool| self.0.iter().filter(|p| test(p)).count();
        count(|p| matches!(p, Part::Day { .. })) == 1
            && count(|p| matches!(p, Part::Month { .. })) == 1
            && count(|p| matches!(p, Part::Year)) == 1
            && count(|p| !matches!(p, Part::Text(_))) == 3
    }

    pub(super) fn is_time(&self) -> bool {
        let twelve = self.has(|p| matches!(p, Part::Hour { hour12: true, .. }));
        self.has(|p| matches!(p, Part::Hour { .. }))
            && twelve == self.has(|p| *p == Part::Period)
            && !self.has(|p| {
                !matches!(
                    p,
                    Part::Hour { .. } | Part::Minute | Part::Period | Part::Text(_)
                )
            })
    }

    pub(super) fn format(&self, at: CivilDateTime, periods: &[String; 2]) -> String {
        use std::fmt::Write;
        let mut out = String::with_capacity(32);
        let number = |out: &mut String, n: i32, pad: bool| {
            // Writing to a string cannot fail.
            let _ = if pad {
                write!(out, "{n:02}")
            } else {
                write!(out, "{n}")
            };
        };
        for part in &self.0 {
            match *part {
                Part::Day { pad } => number(&mut out, at.day.into(), pad),
                Part::Month { pad } => number(&mut out, at.month.into(), pad),
                Part::MonthName { long: false } => out.push_str(month_abbrev(at.month)),
                Part::MonthName { long: true } => out.push_str(
                    MONTH_NAMES
                        .get(usize::from(at.month).wrapping_sub(1))
                        .copied()
                        .unwrap_or_default(),
                ),
                Part::Year => {
                    let _ = write!(out, "{:04}", at.year);
                }
                Part::Weekday { long: false } => out.push_str(weekday_abbrev(at.weekday())),
                Part::Weekday { long: true } => {
                    out.push_str(WEEKDAY_NAMES[usize::from(at.weekday()) % 7]);
                }
                Part::Hour { pad, hour12: false } => number(&mut out, at.hour.into(), pad),
                Part::Hour { pad, hour12: true } => {
                    let hour = match at.hour % 12 {
                        0 => 12,
                        hour => hour,
                    };
                    number(&mut out, hour.into(), pad);
                }
                Part::Minute => number(&mut out, at.minute.into(), true),
                Part::Period => out.push_str(&periods[usize::from(at.hour % 24 >= 12)]),
                Part::Text(c) => out.push(c),
            }
        }
        out
    }
}
