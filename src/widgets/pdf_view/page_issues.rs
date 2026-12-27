//! Failures belong to individual requests, never to a whole document.
use super::*;
use crate::pdf::{PageIssue, PageOperation};
use std::collections::BTreeMap;

pub(super) const RETRY: u64 = 1 << 60;

#[derive(Default)]
pub(super) struct Issues {
    by_page: BTreeMap<usize, Vec<PageIssue>>,
    changed: bool,
    // A page-only retry uses Read. Find would throw away the other results.
    searching: BTreeSet<usize>,
}
impl Issues {
    pub(super) fn reset(&mut self) {
        self.changed |= !self.by_page.is_empty();
        self.by_page.clear();
        self.searching.clear();
    }
    fn retain(&mut self, page: usize, keep: impl Fn(&PageOperation) -> bool) {
        if let Some(issues) = self.by_page.get_mut(&page) {
            let before = issues.len();
            issues.retain(|i| keep(&i.operation));
            self.changed |= issues.len() != before;
            if issues.is_empty() {
                self.by_page.remove(&page);
            }
        }
    }
    pub(super) fn clear_search(&mut self) {
        self.searching.clear();
        self.by_page.retain(|_, issues| {
            let n = issues.len();
            issues.retain(|i| !matches!(i.operation, PageOperation::Search(_)));
            self.changed |= issues.len() != n;
            !issues.is_empty()
        });
    }
    pub(super) fn blocks_text(&self, page: usize) -> bool {
        self.by_page
            .get(&page)
            .is_some_and(|v| v.iter().any(|i| i.operation == PageOperation::Read))
    }
    pub(super) fn drawn(&mut self, part: PdfPart) {
        self.retain(part.page, |op| *op != PageOperation::Draw(part));
    }
    pub(super) fn filter_parts(&mut self, wanted: &mut Vec<PdfPart>) {
        // A changed zoom or tile replaces the failed request. Keep failures
        // for pages out of view, so scrolling away and back is not a retry.
        for p in wanted.iter() {
            self.retain(p.page, |op| match op {
                PageOperation::Draw(part) => wanted.contains(part),
                _ => true,
            });
        }
        wanted.retain(|p| {
            !self
                .by_page
                .get(&p.page)
                .is_some_and(|v| v.iter().any(|i| i.operation == PageOperation::Draw(*p)))
        });
    }
}
impl PdfView {
    /// Outstanding page failures in page order. Several operations may fail on one page.
    pub fn page_issues(&self) -> impl Iterator<Item = &PageIssue> {
        self.issues.by_page.values().flatten()
    }
    /// Whether a failure appeared, cleared or went back to pending since the last call.
    pub fn take_issue_change(&mut self) -> bool {
        std::mem::take(&mut self.issues.changed)
    }
    /// Reopens failed work on one page. Offscreen drawings are requested when
    /// they become visible again. Returns false if there was nothing to retry.
    pub fn retry_page(&mut self, page: usize) -> bool {
        let Some(errors) = self.issues.by_page.remove(&page) else {
            return false;
        };
        self.issues.changed = true;
        let mut read = false;
        for issue in errors {
            match issue.operation {
                PageOperation::Read => read = true,
                PageOperation::Draw(_) => {}
                PageOperation::Search(_) => {
                    self.issues.searching.insert(page);
                    read = true;
                }
            }
        }
        if read && self.reading.insert(page) {
            self.source.ask(PdfAsk::Read(page));
        }
        self.need();
        self.shell.animating |= self.is_waiting();
        true
    }
    pub(super) fn receive_issues(&mut self) -> bool {
        let mut changed = false;
        while let Some(issue) = self.source.take_page_issue() {
            let page = issue.page;
            if !matches!(self.stage, Stage::Open) || page >= self.page_count() {
                continue;
            }
            match &issue.operation {
                PageOperation::Draw(part) => {
                    if part.page != page || !self.asked.contains(part) {
                        continue;
                    }
                    self.asked.retain(|p| p != part);
                }
                PageOperation::Read => {
                    if !self.reading.remove(&page) {
                        continue;
                    }
                    self.copying = false;
                }
                PageOperation::Search(what) => {
                    if what.is_empty()
                        || *what != self.query
                        || self.hits.binary_search_by_key(&page, |h| h.page).is_ok()
                    {
                        continue;
                    }
                }
            }
            self.issues.retain(page, |op| op != &issue.operation);
            self.issues.by_page.entry(page).or_default().push(issue);
            self.issues.changed = true;
            changed = true;
        }
        changed
    }
    pub(super) fn finish_read(&mut self, page: usize, text: &PdfText) {
        self.issues.retain(page, |op| *op != PageOperation::Read);
        if self.issues.searching.remove(&page) {
            let places = text
                .find(&self.query)
                .into_iter()
                .map(|r| text.rects(r))
                .collect();
            self.accept_hits(page, places);
        }
    }
    pub(super) fn accept_hits(&mut self, page: usize, places: Vec<Vec<Rect>>) {
        self.issues
            .retain(page, |op| !matches!(op, PageOperation::Search(_)));
        let start = self.hits.partition_point(|h| h.page < page);
        let end = self.hits.partition_point(|h| h.page <= page);
        let hits = places
            .into_iter()
            .filter(|lines| !lines.is_empty())
            .map(|lines| Hit { page, lines });
        let old_len = self.hits.len();
        self.hits.splice(start..end, hits);
        let added = self.hits.len() - (old_len - (end - start));
        self.hit = self.hit.and_then(|i| {
            if i < start {
                Some(i)
            } else if i >= end {
                Some(i - (end - start) + added)
            } else if i < start + added {
                Some(i)
            } else {
                None
            }
        });
        if self.hit.is_none() && (page >= self.page || self.searched) && added > 0 {
            self.show_hit(start);
        }
    }
    pub(super) fn retry_buttons(&self, doc: &mut Doc, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let height = ctx.control_height();
        for (&page, issues) in self.issues.by_page.range(self.visible_pages()) {
            let Some(area) = self.place(page).intersection(&self.pane.viewport) else {
                continue;
            };
            let Some(issue) = issues.first() else {
                continue;
            };
            let name = format!("Retry page {}", page + 1);
            let label = if ctx.compact { "Retry" } else { &name };
            let width = text_width(label, metrics(ctx).copy) + s.s6;
            let room = area.width - height - s.s4 * 2.;
            if area.height < height + s.s4 || room < width {
                continue;
            }
            let button = Rect::new(area.x + s.s2, area.y + s.s2, width, height);
            let available = room - width - s.s2;
            if available > height {
                let w = (text_width(&issue.reason, t.type_scale.copy) + s.s4).min(available);
                let reason = Rect::new(button.right() + s.s2, button.y, w, height);
                doc.rect(
                    reason,
                    t.radii.md,
                    Some(t.palette.surface_overlay),
                    Some((t.border_width(), t.palette.border)),
                );
                doc.text(
                    reason.inset(Insets::symmetric(s.s2, 0.)),
                    &issue.reason,
                    t.type_scale.copy,
                    t.palette.text,
                );
            }
            doc.stop(
                Stop::new(RETRY + page as u64, button, &name)
                    .labelled(label)
                    .described(&issue.reason)
                    .chrome(Chrome::Button(ButtonVariant::Secondary)),
            );
        }
    }
}
