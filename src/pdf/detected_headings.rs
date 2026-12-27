//! Optional outline fallback for pages whose text has already been extracted.
use super::{PdfHeading, PdfText};
use std::collections::{BTreeMap, HashMap};

/// A detected heading, distinct from the document's own outline.
#[derive(Clone, Debug, PartialEq)]
pub struct DetectedHeading {
    /// Short line as printed.
    pub title: String,
    /// Zero-based page index.
    pub page: usize,
    /// Points from the top of the page.
    pub top: f32,
    /// Estimated level, starting at zero.
    pub depth: usize,
}

/// Incremental outline estimate. Feed pages in any order. Drop to cancel, without retaining pages.
#[derive(Default, Debug)]
pub struct DetectedHeadings {
    pages: BTreeMap<usize, Vec<DetectedHeading>>,
}
impl DetectedHeadings {
    /// Start a scan only if the native outline is empty.
    pub fn fallback(native: &[PdfHeading]) -> Option<Self> {
        native.is_empty().then(Self::default)
    }
    /// Forget all pages.
    pub fn reset(&mut self) {
        self.pages.clear();
    }
    /// Add or replace one page in reading order. No I/O or recognition of scanned images.
    pub fn push(&mut self, page: usize, text: &PdfText) {
        let mut heights: Vec<_> = text
            .letters()
            .iter()
            .map(|l| l.rect.height)
            .filter(|&h| h > 0.)
            .collect();
        let out = self.pages.entry(page).or_default();
        out.clear();
        if heights.is_empty() {
            return;
        }
        let middle = heights.len() / 2;
        let body = *heights.select_nth_unstable_by(middle, f32::total_cmp).1;
        let mut letters = text.letters().iter().peekable();
        while let Some(first) = letters.next() {
            let start = first.range.start;
            let mut end = first.range.end;
            let mut top = first.rect.y;
            let height = first.rect.height;
            // Use vertical centers as well as explicit line breaks. Extractors may insert spaces
            // without supplying a corresponding glyph.
            while let Some(next) = letters.peek() {
                if (next.rect.center().y - first.rect.center().y).abs() > height * 0.5
                    || text
                        .text()
                        .get(end..next.range.start)
                        .is_some_and(|gap| gap.contains('\n'))
                {
                    break;
                }
                top = top.min(next.rect.y);
                end = end.max(next.range.end);
                letters.next();
            }
            let ratio = height / body;
            if ratio < 1.25 {
                continue;
            }
            let title = text.slice(start..end).trim();
            if title.chars().take(121).count() > 120 || !title.chars().any(char::is_alphabetic) {
                continue;
            }
            let depth = if ratio >= 1.7 {
                0
            } else if ratio >= 1.45 {
                1
            } else {
                2
            };
            out.push(DetectedHeading {
                title: title.into(),
                page,
                top,
                depth,
            });
        }
    }
    /// Return candidates in page order. Repeated titles at the same top position are likely
    /// running headers and disappear as more pages arrive. Label this list “Detected headings”.
    pub fn candidates(&self) -> Vec<DetectedHeading> {
        let mut seen = HashMap::new();
        let key = |h: &DetectedHeading| (h.title.to_lowercase(), (h.top / 4.).round() as i32);
        for h in self.pages.values().flatten() {
            seen.entry(key(h))
                .and_modify(|page| {
                    if *page != Some(h.page) {
                        *page = None;
                    }
                })
                .or_insert(Some(h.page));
        }
        self.pages
            .values()
            .flatten()
            .filter(|h| seen.get(&key(h)) == Some(&Some(h.page)))
            .cloned()
            .collect()
    }
}
