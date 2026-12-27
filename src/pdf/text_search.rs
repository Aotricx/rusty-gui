//! Matching normalized characters while retaining original page offsets.
use super::PdfText;
use std::ops::Range;

/// How to compare a query with the decoded text of a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    /// Keep letter case. By default both sides use Unicode lowercase.
    pub case_sensitive: bool,
    /// Join letters separated by a hyphen and a line break.
    pub join_hyphens: bool,
}

impl PdfText {
    /// Non-overlapping occurrences in original UTF-8 bytes, suitable for [`Self::rects`].
    /// Both sides collapse whitespace and an empty query yields no matches.
    #[must_use]
    pub fn find_with(&self, query: &str, options: SearchOptions) -> Vec<Range<usize>> {
        let mut hits = Vec::new();
        let query = query.trim();
        if !query.is_empty() {
            let query = Mapped::with(query, options);
            Mapped::with(self.text(), options)
                .matches(&query.chars, false, |_, bytes| hits.push(bytes));
        }
        hits
    }
}

pub(super) struct Mapped {
    pub chars: Vec<char>,
    pub bytes: Vec<Range<usize>>,
}
impl Mapped {
    pub fn new(text: &str) -> Self {
        Self::with(
            text,
            SearchOptions {
                case_sensitive: true,
                join_hyphens: false,
            },
        )
    }
    fn with(text: &str, options: SearchOptions) -> Self {
        let mut out = Self {
            chars: Vec::new(),
            bytes: Vec::new(),
        };
        let mut letters = text.char_indices();
        while let Some((at, c)) = letters.next() {
            let end = at + c.len_utf8();
            if options.join_hyphens
                && matches!(c, '-' | '‐' | '\u{ad}')
                && out.chars.last().is_some_and(|c| c.is_alphabetic())
            {
                let rest = &text[end..];
                let word = rest.trim_start();
                let spaces = &rest[..rest.len() - word.len()];
                if spaces.contains(['\n', '\r']) && word.starts_with(char::is_alphabetic) {
                    for _ in spaces.chars() {
                        letters.next();
                    }
                    continue;
                }
            }
            if c.is_whitespace() && out.chars.last() == Some(&' ') {
                if let Some(last) = out.bytes.last_mut() {
                    last.end = end;
                }
                continue;
            }
            if options.case_sensitive || c.is_whitespace() {
                out.chars.push(if c.is_whitespace() { ' ' } else { c });
                out.bytes.push(at..end);
            } else {
                for folded in c.to_lowercase() {
                    out.chars.push(folded);
                    out.bytes.push(at..end);
                }
            }
        }
        out
    }
    /// Linear even for overlapping occurrences of a long repeated phrase.
    pub fn matches(
        &self,
        needle: &[char],
        overlap: bool,
        mut found: impl FnMut(Range<usize>, Range<usize>),
    ) {
        if needle.is_empty() || needle.len() > self.chars.len() {
            return;
        }
        let mut prefix = vec![0; needle.len()];
        let mut n = 0;
        for i in 1..needle.len() {
            while n > 0 && needle[n] != needle[i] {
                n = prefix[n - 1];
            }
            n += usize::from(needle[n] == needle[i]);
            prefix[i] = n;
        }
        n = 0;
        for (i, &c) in self.chars.iter().enumerate() {
            while n > 0 && needle[n] != c {
                n = prefix[n - 1];
            }
            n += usize::from(needle[n] == c);
            if n == needle.len() {
                let first = i + 1 - n;
                found(first..i + 1, self.bytes[first].start..self.bytes[i].end);
                n = if overlap { prefix[n - 1] } else { 0 };
            }
        }
    }
}
