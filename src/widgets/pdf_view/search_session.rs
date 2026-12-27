//! Incremental page search for a find bar owned by the application.
use super::PdfView;
use crate::{
    Rect,
    pdf::{PdfText, SearchOptions},
};
use std::{
    collections::{BTreeMap, HashMap},
    ops::{
        Bound::{Excluded, Unbounded},
        Range,
    },
};

/// Counts for one generation of a page search.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct PdfSearchProgress {
    /// Distinct replies, including failed and blank pages.
    pub completed: usize,
    /// Pages whose text could not be read.
    pub failed: usize,
    /// Pages containing nonblank text.
    pub searchable: usize,
    /// Number of matches so far.
    pub total: usize,
    /// One-based position of the active match, if one has been visited.
    pub current: Option<usize>,
}

/// A match in original document coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfSearchHit {
    /// Page number, starting at zero.
    pub page: usize,
    /// Source bytes in that page's text.
    pub range: Range<usize>,
    /// Boxes on the page, before rotation and zoom.
    pub lines: Vec<Rect>,
}

/// Visible part of a search result in window coordinates.
pub struct PdfVisibleHit<'a> {
    /// Original match.
    pub hit: &'a PdfSearchHit,
    /// Clipped line boxes.
    pub lines: Vec<Rect>,
    /// Whether this match owns the current search position.
    pub active: bool,
}

/// A host-fed search independent of the source's built-in search. Results are
/// indexed by page so navigation never depends on the order replies arrived.
#[derive(Default)]
pub struct PdfSearchSession {
    token: u64,
    query: String,
    options: SearchOptions,
    pages: HashMap<usize, Option<bool>>,
    hits: BTreeMap<usize, Vec<PdfSearchHit>>,
    cursor: Option<(usize, usize)>,
    progress: PdfSearchProgress,
}
impl PdfSearchSession {
    /// Replaces the previous search. Return this generation with each reply.
    /// A blank query cancels the search.
    pub fn start(&mut self, query: &str, options: SearchOptions) -> u64 {
        *self = Self {
            token: self.token.wrapping_add(1),
            query: query.trim().into(),
            options,
            ..Self::default()
        };
        self.token
    }
    /// Invalidates outstanding replies and clears matches.
    pub fn cancel(&mut self) {
        self.start("", SearchOptions::default());
    }
    /// Replaces one page. Supply `None` for a failed read. False means a stale
    /// or cancelled request, and nothing changes.
    pub fn supply(&mut self, token: u64, page: usize, text: Option<&PdfText>) -> bool {
        if self.query.is_empty() || token != self.token {
            return false;
        }
        let status = text.map(|t| !t.text().trim().is_empty());
        let p = &mut self.progress;
        if let Some(old) = self.pages.insert(page, status) {
            p.failed -= usize::from(old.is_none());
            p.searchable -= usize::from(old == Some(true));
        }
        p.completed = self.pages.len();
        p.failed += usize::from(status.is_none());
        p.searchable += usize::from(status == Some(true));
        let hits: Vec<_> = text
            .into_iter()
            .flat_map(|t| {
                t.find_with(&self.query, self.options)
                    .into_iter()
                    .map(move |range| PdfSearchHit {
                        page,
                        lines: t.rects(range.clone()),
                        range,
                    })
            })
            .collect();
        let old = self.hits.remove(&page).unwrap_or_default();
        p.total = p.total - old.len() + hits.len();
        if let Some((on, i)) = self.cursor {
            if page < on {
                p.current = p.current.map(|n| n - old.len() + hits.len());
            } else if page == on {
                let at = old
                    .get(i)
                    .and_then(|hit| hits.iter().position(|h| h.range == hit.range));
                self.cursor = at.map(|n| (page, n));
                p.current = p.current.zip(at).map(|(n, j)| n - i + j);
            }
        }
        if !hits.is_empty() {
            self.hits.insert(page, hits);
        }
        true
    }
    /// Partial counts throughout the scan.
    #[must_use]
    pub fn progress(&self) -> PdfSearchProgress {
        self.progress
    }
    /// The active match, if any.
    #[must_use]
    pub fn current(&self) -> Option<&PdfSearchHit> {
        let (page, index) = self.cursor?;
        self.hits.get(&page)?.get(index)
    }
    /// Visit the next or previous occurrence, wrapping at both ends.
    pub fn step(&mut self, back: bool) -> Option<&PdfSearchHit> {
        let total = self.progress.total;
        if total == 0 {
            return None;
        }
        let index = self.cursor.and_then(|(page, i)| {
            if back {
                if i > 0 {
                    return Some((page, i - 1));
                }
                self.hits
                    .range(..page)
                    .next_back()
                    .map(|(&p, v)| (p, v.len() - 1))
            } else {
                if i + 1 < self.hits.get(&page)?.len() {
                    return Some((page, i + 1));
                }
                self.hits
                    .range((Excluded(page), Unbounded))
                    .next()
                    .map(|(&p, _)| (p, 0))
            }
        });
        self.cursor = index.or_else(|| {
            if back {
                self.hits.last_key_value().map(|(&p, v)| (p, v.len() - 1))
            } else {
                self.hits.first_key_value().map(|(&p, _)| (p, 0))
            }
        });
        self.progress.current = Some(match (index, self.progress.current) {
            (Some(_), Some(n)) if back => n - 1,
            (Some(_), Some(n)) => n + 1,
            _ if back => total,
            _ => 1,
        });
        self.current()
    }
    /// Projects just the visible results after layout.
    #[must_use]
    pub fn visible_hits(&self, view: &PdfView) -> Vec<PdfVisibleHit<'_>> {
        let mut out = Vec::new();
        for (&page, hits) in self.hits.range(view.visible_pages()) {
            for (i, hit) in hits.iter().enumerate() {
                let lines: Vec<_> = hit
                    .lines
                    .iter()
                    .filter_map(|&r| view.page_rect(page, r))
                    .collect();
                if !lines.is_empty() {
                    out.push(PdfVisibleHit {
                        hit,
                        lines,
                        active: self.cursor == Some((page, i)),
                    });
                }
            }
        }
        out
    }
    pub(super) fn active(&self) -> bool {
        !self.query.is_empty()
    }
}

impl PdfView {
    /// Custom search shown on these pages.
    #[must_use]
    pub fn search_session(&self) -> &PdfSearchSession {
        &self.session
    }
    /// Start or feed the custom search. Request a redraw as replies arrive.
    pub fn search_session_mut(&mut self) -> &mut PdfSearchSession {
        &mut self.session
    }
    /// Advances the custom search and reveals its first line, including after a turn.
    pub fn step_search(&mut self, back: bool) -> bool {
        let Some(hit) = self.session.step(back) else {
            return false;
        };
        let (page, line) = (hit.page, hit.lines.first().copied());
        if page >= self.page_count() {
            return false;
        }
        self.go_to(page, line.map(|r| r.y));
        if let Some(r) = line {
            self.reveal(page, r);
        }
        true
    }
}
