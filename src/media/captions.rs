//! Words that belong to a film or a sound. See [`Captions`].
use crate::svg::xml::decode_entities;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Cue {
    from: Duration,
    to: Duration,
    text: String,
}

/// What is said in a film, with its times: a WebVTT or SubRip (`.vtt`, `.srt`) file.
///
/// ```
/// use rusty_gui::media::Captions;
/// use std::time::Duration;
///
/// let words = Captions::parse("WEBVTT\n\n00:01.000 --> 00:03.500\n<v Ada>Look, a turtle!");
/// assert_eq!(words.at(Duration::from_secs(2)).as_deref(), Some("Look, a turtle!"));
/// assert_eq!(words.at(Duration::from_secs(4)), None);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Captions {
    /// By their beginning.
    cues: Vec<Cue>,
    /// The latest end of each cue and all before it.
    ends: Vec<Duration>,
}
impl Captions {
    /// Reads either kind of file. What it does not understand is left out, so a file of another kind
    /// gives none. Styles and places are not used: the words stand below the middle, as people set
    /// them.
    #[must_use]
    pub fn parse(file: &str) -> Self {
        let mut cues = Vec::new();
        let mut lines = file.trim_start_matches('\u{feff}').lines().map(str::trim);
        while let Some(line) = lines.next() {
            let Some((from, to)) = times(line) else {
                continue;
            };
            let mut text = String::new();
            for line in lines.by_ref().take_while(|line| !line.is_empty()) {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&plain(line));
            }
            if to > from && !text.trim().is_empty() {
                cues.push(Cue { from, to, text });
            }
        }
        cues.sort_by_key(|cue| cue.from);
        let mut latest = Duration::ZERO;
        let ends = cues.iter().map(|cue| {
            latest = latest.max(cue.to);
            latest
        });
        let ends = ends.collect();
        Self { cues, ends }
    }
    /// Whether there are no words in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cues.is_empty()
    }
    /// What to show at `time`. Several that overlap stand below each other.
    #[must_use]
    pub fn at(&self, time: Duration) -> Option<String> {
        let begun = self.cues.partition_point(|cue| cue.from <= time);
        // Nothing before the last cue that ends later can still be there.
        let first = self.ends[..begun].partition_point(|end| *end <= time);
        let now = self.cues[first..begun].iter().filter(|cue| cue.to > time);
        let all: Vec<&str> = now.map(|cue| cue.text.as_str()).collect();
        (!all.is_empty()).then(|| all.join("\n"))
    }
}

/// `00:01.000 --> 00:03.500 align:start`
fn times(line: &str) -> Option<(Duration, Duration)> {
    let (from, rest) = line.split_once("-->")?;
    Some((time(from.trim())?, time(rest.split_whitespace().next()?)?))
}
/// `1:02:03.450`, `02:03.450` or `00:02:03,450`.
fn time(text: &str) -> Option<Duration> {
    let (whole, part) = text.split_once(['.', ',']).unwrap_or((text, "0"));
    let mut seconds = 0u64;
    for field in whole.split(':') {
        seconds = seconds.checked_mul(60)?.checked_add(field.parse().ok()?)?;
    }
    let digits = part.get(..part.len().min(3))?;
    let scale = 10u64.pow(3 - digits.len() as u32);
    let ms = digits.parse::<u64>().ok()? * scale;
    Duration::from_secs(seconds).checked_add(Duration::from_millis(ms))
}
/// Without the marks for italics, voices and places.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(['<', '{']) {
        let (before, mark) = rest.split_at(at);
        out.push_str(before);
        let close = if mark.starts_with('<') { '>' } else { '}' };
        // A brace is a mark only before a backslash, as in `{\an8}`.
        let is_mark = close == '>' || mark[1..].starts_with('\\');
        match mark.find(close) {
            Some(end) if is_mark => rest = &mark[end + 1..],
            _ => {
                out.push_str(&mark[..1]);
                rest = &mark[1..];
            }
        }
    }
    out.push_str(rest);
    decode_entities(&out.replace("&nbsp;", "\u{a0}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(words: &Captions, seconds: f64) -> Option<String> {
        words.at(Duration::from_secs_f64(seconds))
    }

    #[test]
    fn both_kinds_of_files_are_read_and_marks_are_left_out() {
        let web = "\u{feff}WEBVTT - reef\nKind: captions\n\nNOTE made by hand\n\nSTYLE\n::cue {}\n\n\
                   first\n00:01.000 --> 00:03.000 align:start line:0\n<v Ada><i>Tea &amp; turtles</i>\nboth\n\n\
                   00:02.500 --> 00:04.000\n1 < 2 {really}\n";
        let words = Captions::parse(web);
        assert_eq!(at(&words, 0.9), None);
        assert_eq!(at(&words, 1.0).as_deref(), Some("Tea & turtles\nboth"));
        assert_eq!(
            at(&words, 2.6).as_deref(),
            Some("Tea & turtles\nboth\n1 < 2 {really}")
        );
        assert_eq!(at(&words, 3.0).as_deref(), Some("1 < 2 {really}"));
        assert_eq!(at(&words, 4.0), None);

        let rip = "1\r\n01:00:00,500 --> 01:00:02,000\r\n{\\an8}<font color=\"red\">Up here</font>\r\n\r\n2\r\n";
        let words = Captions::parse(rip);
        assert_eq!(at(&words, 3601.).as_deref(), Some("Up here"));
    }

    #[test]
    fn a_long_cue_is_still_there_after_short_ones_and_order_does_not_matter() {
        let words = Captions::parse(
            "00:05.000 --> 00:06.000\nshort\n\n00:01.000 --> 00:10.000\nlong\n\n00:07.000 --> 00:08.000\nlater\n",
        );
        assert_eq!(at(&words, 6.5).as_deref(), Some("long"));
        assert_eq!(at(&words, 7.5).as_deref(), Some("long\nlater"));
        assert_eq!(at(&words, 9.).as_deref(), Some("long"));
    }

    #[test]
    fn what_is_no_caption_file_gives_none() {
        for file in [
            "",
            "hello",
            "a --> b\nx",
            "00:05.000 --> 00:01.000\nbackwards",
            "99999999999999999999:00 --> 1:00\nx",
            "00:01.é --> 00:02.é\nx",
        ] {
            assert!(Captions::parse(file).is_empty(), "{file}");
        }
    }
}
