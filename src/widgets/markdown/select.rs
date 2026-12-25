//! Choosing text of a page with the pointer, a held finger or the keyboard.
use super::{Fragment, MarkdownView, Page};
use crate::{
    Canvas, Point, Rect, UiContext,
    clipboard::{Clipboard, SystemClipboard},
    input::marks::{Marks, report},
    text::{
        TextLayout,
        segmentation::{next_grapheme, prev_grapheme, word_range_at},
    },
};
use std::{cell::RefCell, ops::Range, rc::Rc};

/// Two ends in bytes of the text of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Chosen {
    /// The end that stays.
    pub anchor: usize,
    /// The end that moves.
    pub head: usize,
}
impl Chosen {
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

/// How far `p` is from `r`, first down the page and then along the line.
fn away(p: Point, r: Rect) -> (f32, f32) {
    let y = (r.y - p.y).max(p.y - r.bottom()).max(0.);
    let x = (r.x - p.x).max(p.x - r.right()).max(0.);
    (y, x)
}

impl Page {
    /// Adds what stands between two parts when they are copied. Nothing before the first.
    pub fn between(&mut self, with: &str) {
        if !self.text.is_empty() {
            self.text.push_str(with);
        }
    }
    fn letters(&self, f: &Fragment) -> TextLayout {
        TextLayout::single_line(&self.text[f.bytes.clone()], f.size, f.style.weight)
    }
    /// Where `range` lies in `f`.
    fn chosen(&self, f: &Fragment, range: &Range<usize>) -> Vec<Rect> {
        let part = range.start.max(f.bytes.start)..range.end.min(f.bytes.end);
        if part.start >= part.end {
            return Vec::new();
        }
        if part == f.bytes {
            return vec![f.rect];
        }
        let at = part.start - f.bytes.start..part.end - f.bytes.start;
        let pieces = self.letters(f);
        let pieces = pieces.pieces(0, at).into_iter();
        pieces
            .map(|p| Rect::new(f.rect.x + f.inset + p.x, f.rect.y, p.width, f.rect.height))
            .collect()
    }
}

impl MarkdownView {
    /// Whether text lies under `p`, which a press begins to choose.
    pub(super) fn over_text(&self, p: Point) -> bool {
        self.bounds.contains_half_open(p)
            && ((self.page.fragments.iter())
                .any(|f| !f.bytes.is_empty() && f.rect.contains_half_open(p))
                || self.code.iter().any(|c| c.lines_contain(p)))
    }
    /// The words of the link at `p`.
    pub(super) fn link_text(&self, p: Point) -> Option<Range<usize>> {
        let all = &self.page.fragments;
        let link = all.iter().find(|f| f.rect.contains_half_open(p))?;
        let link = link.style.link?;
        let mut parts = all.iter().filter(|f| f.style.link == Some(link));
        let first = parts.next()?.bytes.clone();
        let (from, to) = parts.fold((first.start, first.end), |(from, to), f| {
            (from.min(f.bytes.start), to.max(f.bytes.end))
        });
        Some(from..to)
    }
    /// The byte of the text of the page nearest to `p`.
    pub(super) fn byte_at(&self, p: Point, ctx: &UiContext<'_>) -> usize {
        let near = |a: &(f32, f32), b: &(f32, f32)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1));
        let words = (self.page.fragments.iter())
            .filter(|f| !f.bytes.is_empty())
            .map(|f| (away(p, f.rect), f))
            .min_by(|a, b| near(&a.0, &b.0));
        let code = (self.code.iter().zip(&self.page.code))
            .map(|(block, bytes)| (away(p, block.bounds()), block, bytes))
            .min_by(|a, b| near(&a.0, &b.0));
        match (words, code) {
            (Some((far, _)), Some((to, block, bytes))) if near(&to, &far).is_lt() => {
                bytes.start + block.byte_at(p, ctx)
            }
            (None, Some((_, block, bytes))) => bytes.start + block.byte_at(p, ctx),
            (Some((_, f)), _) => {
                let layout = self.page.letters(f);
                let at = Point::new(p.x - f.rect.x - f.inset, 0.);
                f.bytes.start + layout.hit_test(at).byte
            }
            (None, None) => 0,
        }
    }
    pub(super) fn choose(&mut self, anchor: usize, head: usize) {
        self.chosen = Some(Chosen { anchor, head });
        self.tell_code();
    }
    /// Shows in every block of code what is chosen of it.
    pub(super) fn tell_code(&mut self) {
        let range = self.chosen.map_or(0..0, Chosen::range);
        for (block, bytes) in self.code.iter_mut().zip(&self.page.code) {
            let from = range.start.max(bytes.start);
            let to = range.end.min(bytes.end);
            block.chosen = (from < to).then(|| from - bytes.start..to - bytes.start);
        }
    }
    /// The word at `byte`, or with three clicks its line.
    pub(super) fn choose_around(&mut self, byte: usize, clicks: u8) {
        let text = &self.page.text;
        let range = if clicks > 2 {
            let from = text[..byte].rfind('\n').map_or(0, |n| n + 1);
            from..text[byte..].find('\n').map_or(text.len(), |n| byte + n)
        } else {
            word_range_at(text, byte)
        };
        self.choose(range.start, range.end);
    }
    /// The text that is chosen, as it is copied.
    pub fn selected_text(&self) -> Option<&str> {
        let range = self.chosen?.range();
        self.page.text.get(range).filter(|text| !text.is_empty())
    }
    /// The clipboard of the application, or the one of the system.
    fn shared(&mut self) -> Rc<RefCell<dyn Clipboard>> {
        let system = || Rc::new(RefCell::new(SystemClipboard::new())) as Rc<RefCell<dyn Clipboard>>;
        self.clipboard.get_or_insert_with(system).clone()
    }
    pub(super) fn copy_chosen(&mut self) -> bool {
        let clipboard = self.shared();
        let Some(text) = self.selected_text() else {
            return false;
        };
        let _ = clipboard.borrow_mut().write_text(text);
        true
    }
    /// Middle-click pasting, where the system has it.
    pub(super) fn offer_chosen(&mut self) {
        let clipboard = self.shared();
        if let Some(text) = self.selected_text() {
            clipboard.borrow_mut().offer_selection(text);
        }
    }
    /// Moves the end by a letter in the order of reading.
    pub(super) fn extend(&mut self, back: bool) {
        if let Some(chosen) = self.chosen {
            let text = &self.page.text;
            let head = if back {
                prev_grapheme(text, chosen.head)
            } else {
                next_grapheme(text, chosen.head)
            };
            self.choose(chosen.anchor, head);
        }
    }
    /// What was chosen stays chosen while text is added below it, and not when it changed.
    pub(super) fn keep_chosen(&mut self, before: &str) {
        self.chosen = self.chosen.filter(|chosen| {
            let end = chosen.range().end;
            before.get(..end).is_some() && before.get(..end) == self.page.text.get(..end)
        });
        self.tell_code();
    }

    /// Paints what is chosen, below the letters, and tells a touch surface where it ends.
    pub(super) fn paint_chosen(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let Some(chosen) = self.chosen.filter(|c| c.anchor != c.head) else {
            return;
        };
        let range = chosen.range();
        let mut ends = None::<(Rect, Rect)>;
        let mut seen = |first: Rect, last: Rect| {
            let from = ends.map_or(first, |(from, _)| from);
            ends = Some((from, last));
        };
        let mut code = self.code.iter().zip(&self.page.code).peekable();
        for f in &self.page.fragments {
            while let Some((block, _)) = code.next_if(|(_, bytes)| bytes.end <= f.bytes.start) {
                if let Some((a, b)) = block.chosen_ends(ctx) {
                    seen(a, b);
                }
            }
            let mut lines = self.page.chosen(f, &range);
            for r in &lines {
                if r.intersection(&self.bounds).is_some() {
                    c.fill_rect(*r, ctx.theme.palette.selected);
                }
            }
            // The ends are carets: before the first letter and behind the last.
            let rtl = |at: usize| {
                let letters = self.page.letters(f);
                let of = |r: Range<usize>| letters.pieces(0, r).first().is_some_and(|p| p.rtl);
                of(at..f.bytes.len())
            };
            if let (Some(first), Some(last)) = (lines.first().copied(), lines.pop()) {
                let rtl = rtl(range.start.saturating_sub(f.bytes.start));
                let (a, b) = if rtl {
                    (last.right(), first.x)
                } else {
                    (first.x, last.right())
                };
                seen(
                    Rect::new(a, first.y, 0., first.height),
                    Rect::new(b, last.y, 0., last.height),
                );
            }
        }
        for (block, _) in code {
            if let Some((a, b)) = block.chosen_ends(ctx) {
                seen(a, b);
            }
        }
        if let Some((from, to)) = ends {
            let forward = chosen.anchor <= chosen.head;
            let (anchor, head) = if forward { (from, to) } else { (to, from) };
            report(Marks {
                anchor,
                head,
                clip: c.current_clip(),
                editable: false,
            });
        }
    }
}
