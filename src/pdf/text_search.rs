//! Matching normalized characters while retaining original page offsets.
use std::ops::Range;

pub(super) struct Mapped {
    pub chars: Vec<char>,
    pub bytes: Vec<Range<usize>>,
}
impl Mapped {
    pub fn new(text: &str) -> Self {
        let mut out = Self {
            chars: Vec::new(),
            bytes: Vec::new(),
        };
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            if c.is_whitespace() && out.chars.last() == Some(&' ') {
                if let Some(last) = out.bytes.last_mut() {
                    last.end = end;
                }
                continue;
            }
            out.chars.push(if c.is_whitespace() { ' ' } else { c });
            out.bytes.push(at..end);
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
