//! Numbers that say how things are going: a number that rolls to its new value, bars with names, a
//! dial, a year of activity, and a frame of light around work in progress.

mod activity_calendar;
mod animated_number;
mod bar_chart;
mod gauge;
mod glow_frame;

pub use activity_calendar::ActivityCalendar;
pub use animated_number::{AnimatedNumber, NumberSize};
pub use bar_chart::{BarChart, BarDirection};
pub use gauge::{Gauge, GaugeZone, ZoneTone};
pub use glow_frame::GlowFrame;

/// Writes `value` with a sign for every three digits.
pub(super) fn write_number(value: f64, decimals: usize, [group, point]: [char; 2]) -> String {
    let plain = format!("{:.decimals$}", value.abs());
    let (whole, rest) = plain.split_once('.').unwrap_or((&plain, ""));
    let zero = plain.bytes().all(|b| matches!(b, b'0' | b'.'));
    let mut out = String::with_capacity(plain.len() + whole.len() / 3 + 2);
    if value < 0. && !zero {
        // A real minus sign is as wide as a digit.
        out.push('\u{2212}');
    }
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(digit);
    }
    if !rest.is_empty() {
        out.push(point);
        out.push_str(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::write_number;

    #[test]
    fn numbers_are_grouped_by_three() {
        for (value, decimals, text) in [
            (0., 0, "0"),
            (999., 0, "999"),
            (1_000., 0, "1,000"),
            (1_234_567.891, 2, "1,234,567.89"),
            (-1_234.5, 1, "\u{2212}1,234.5"),
            (-0.2, 0, "0"),
        ] {
            assert_eq!(write_number(value, decimals, [',', '.']), text);
        }
        assert_eq!(write_number(1234.5, 1, ['.', ',']), "1.234,5");
    }
}
mod series;
pub use series::{SeriesChart, SeriesState};
