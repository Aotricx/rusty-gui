//! Reattaching a note to the same passage after a document changes.
use super::{PdfText, text_search::Mapped};
use std::ops::Range;

const CONTEXT: usize = 32;

/// A passage and nearby words for storage alongside a document identifier.
#[derive(Clone, PartialEq, Eq)]
pub struct PdfQuote {
    /// Original zero-based page number. The host chooses which page to resolve against.
    pub page: usize,
    /// Original UTF-8 byte range.
    pub range: Range<usize>,
    /// Original selected text.
    pub quote: String,
    /// Up to 32 preceding characters.
    pub before: String,
    /// Up to 32 following characters.
    pub after: String,
}

/// Whether the passage can be placed without guessing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuoteMatch {
    /// Unique best match, in UTF-8 bytes of the supplied page.
    Found(Range<usize>),
    /// At least two places share the strongest evidence.
    Ambiguous,
    /// The page no longer contains the quote.
    Orphan,
}
impl PdfQuote {
    /// Captures a nonblank range at character boundaries.
    #[must_use]
    pub fn capture(page: usize, text: &PdfText, range: Range<usize>) -> Option<Self> {
        let text = text.text();
        let quote = text.get(range.clone())?;
        if quote.trim().is_empty() {
            return None;
        }
        let before = &text[..range.start];
        let start = before
            .char_indices()
            .rev()
            .nth(CONTEXT - 1)
            .map_or(0, |(i, _)| i);
        Some(Self {
            page,
            quote: quote.to_owned(),
            before: before[start..].into(),
            after: text[range.end..].chars().take(CONTEXT).collect(),
            range,
        })
    }
    /// Checks the original location first. On a changed page, match whitespace
    /// runs alike and compare both neighbors, without using distance to break ties.
    #[must_use]
    pub fn resolve(&self, text: &PdfText) -> QuoteMatch {
        let raw = text.text();
        if self.quote.trim().is_empty() {
            return QuoteMatch::Orphan;
        }
        if raw.get(self.range.clone()) == Some(self.quote.as_str())
            && raw[..self.range.start].ends_with(&self.before)
            && raw[self.range.end..].starts_with(&self.after)
        {
            return QuoteMatch::Found(self.range.clone());
        }
        let page = Mapped::new(raw);
        let needle = Mapped::new(&self.quote);
        let before = Mapped::new(&self.before);
        let after = Mapped::new(&self.after);
        let mut best = None;
        let mut answer = QuoteMatch::Orphan;
        page.matches(&needle.chars, true, |at, bytes| {
            let left = page.chars[..at.start]
                .iter()
                .rev()
                .zip(before.chars.iter().rev())
                .take(CONTEXT)
                .take_while(|(a, b)| a == b)
                .count();
            let right = page.chars[at.end..]
                .iter()
                .zip(&after.chars)
                .take(CONTEXT)
                .take_while(|(a, b)| a == b)
                .count();
            let score = Some(left + right);
            if score > best {
                best = score;
                answer = QuoteMatch::Found(bytes);
            } else if score == best {
                answer = QuoteMatch::Ambiguous;
            }
        });
        answer
    }
}
