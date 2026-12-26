//! Find and replace over a document.

use super::document::Document;
use std::ops::Range;

/// Search options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    /// Match letter case exactly. Without it ASCII letters fold; other
    /// characters match exactly.
    pub case_sensitive: bool,
    /// Match only where both ends touch a non-word character.
    pub whole_word: bool,
}

/// Matches stop being collected at this count; callers show "10000+".
pub const MATCH_LIMIT: usize = 10_000;

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Search state: the query and every match in the document.
#[derive(Clone, Debug, Default)]
pub struct Finder {
    query: String,
    options: FindOptions,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
    stamp: Option<u64>,
    truncated: bool,
}

impl Finder {
    /// Creates an empty finder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The search text.
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Current options.
    #[must_use]
    pub fn options(&self) -> FindOptions {
        self.options
    }

    /// Sets the query; matches are recomputed on the next [`Self::update`].
    pub fn set_query(&mut self, query: &str) {
        if self.query != query {
            self.query = query.to_owned();
            self.stamp = None;
        }
    }

    /// Changes options; matches are recomputed on the next [`Self::update`].
    pub fn set_options(&mut self, options: FindOptions) {
        if self.options != options {
            self.options = options;
            self.stamp = None;
        }
    }

    /// All matches found, in order, at most `MATCH_LIMIT`.
    #[must_use]
    pub fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }

    /// `true` when more matches exist than were collected.
    #[must_use]
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Index of the highlighted match.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// The highlighted match.
    #[must_use]
    pub fn current_match(&self) -> Option<Range<usize>> {
        self.current.and_then(|i| self.matches.get(i).cloned())
    }

    /// Recomputes matches when the query, options or document changed, keeping
    /// the match at or after `near` (a byte offset) highlighted.
    pub fn update(&mut self, doc: &Document, near: usize) {
        if self.stamp == Some(doc.revision()) {
            return;
        }
        self.stamp = Some(doc.revision());
        self.matches.clear();
        self.truncated = false;
        let mut found = matches(doc, &self.query, self.options);
        self.matches.extend(found.by_ref().take(MATCH_LIMIT));
        self.truncated = found.next().is_some();
        self.current = if self.matches.is_empty() {
            None
        } else {
            Some(
                self.matches
                    .iter()
                    .position(|m| m.start >= near)
                    .unwrap_or(0),
            )
        };
    }

    /// When highlights were capped, build one undoable replacement instead of
    /// allocating a selection and a history entry for every occurrence.
    pub(crate) fn replace_span(
        &self,
        doc: &Document,
        with: &str,
    ) -> Option<(Range<usize>, String)> {
        let mut found = matches(doc, &self.query, self.options);
        let mut span = found.next()?;
        let mut text = with.to_owned();
        for next in found {
            text.push_str(doc.slice(span.end..next.start));
            text.push_str(with);
            span.end = next.end;
        }
        Some((span, text))
    }

    /// Highlights the next match (wrapping) and returns it.
    pub fn forward(&mut self) -> Option<Range<usize>> {
        self.step(1)
    }

    /// Highlights the previous match (wrapping) and returns it.
    pub fn backward(&mut self) -> Option<Range<usize>> {
        self.step(-1)
    }

    fn step(&mut self, d: isize) -> Option<Range<usize>> {
        let n = self.matches.len() as isize;
        if n == 0 {
            return None;
        }
        let i = (self
            .current
            .map_or(if d > 0 { -1 } else { 0 }, |c| c as isize)
            + d)
            .rem_euclid(n);
        self.current = Some(i as usize);
        self.current_match()
    }

    /// Makes the first match at or after `offset` the highlighted one.
    pub fn seek(&mut self, offset: usize) {
        if let Some(i) = self.matches.iter().position(|m| m.start >= offset) {
            self.current = Some(i);
        } else if !self.matches.is_empty() {
            self.current = Some(0);
        }
    }
}

fn matches<'a>(
    doc: &'a Document,
    query: &'a str,
    options: FindOptions,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let t = doc.text().as_bytes();
    let q = query.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        let first = *q.first()?;
        while i + q.len() <= t.len() {
            let start = i;
            let end = start + q.len();
            i += 1;
            let same = if options.case_sensitive {
                t[start] == first && &t[start..end] == q
            } else {
                t[start].eq_ignore_ascii_case(&first) && t[start..end].eq_ignore_ascii_case(q)
            };
            // A complete UTF-8 query can only match at character boundaries.
            if same
                && (!options.whole_word
                    || ((start == 0 || !is_word(t[start - 1]))
                        && (end == t.len() || !is_word(t[end]))))
            {
                i = end;
                return Some(start..end);
            }
        }
        None
    })
}
