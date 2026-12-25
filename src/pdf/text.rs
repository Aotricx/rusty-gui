//! The letters of a page as a text a person can search, select and copy.
use super::page::Letter;
use crate::geometry::{Point, Rect};
use std::ops::Range;

/// One letter of a page, or a few that are drawn as one.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfLetter {
    /// Its bytes in the text of the page.
    pub range: Range<usize>,
    /// Where it is, in points from the top left corner of the page.
    pub rect: Rect,
}

/// The text of a page and where each letter of it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PdfText {
    text: String,
    letters: Vec<PdfLetter>,
}

fn is_leftward(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(u32::from(c), 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc | 0x10800..=0x10fff | 0x1e800..=0x1efff)
    })
}
/// Letters that fonts join into one.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            '\u{a0}' | '\t' | '\n' | '\r' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}
fn whole(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let right = (a.x + a.width).max(b.x + b.width);
    let bottom = (a.y + a.height).max(b.y + b.height);
    Rect::new(x, y, right - x, bottom - y)
}
/// Whether two letters stand on one line.
fn beside(a: Rect, b: Rect) -> bool {
    let shared = |a: f32, aw: f32, b: f32, bw: f32| (a + aw).min(b + bw) - a.max(b);
    let rows = shared(a.y, a.height, b.y, b.height) > 0.5 * a.height.min(b.height);
    let columns = shared(a.x, a.width, b.x, b.width) > 0.5 * a.width.min(b.width);
    rows || (columns && a.height > a.width * 3.)
}

impl PdfText {
    /// A text that something else read. Letters that are not in the text are left out.
    pub fn new(text: String, letters: Vec<PdfLetter>) -> Self {
        let mut letters = letters;
        letters.retain(|l| {
            let r = &l.range;
            let there = text.get(r.clone()).is_some_and(|t| !t.is_empty());
            let sides = [l.rect.x, l.rect.y, l.rect.width, l.rect.height];
            there && sides.iter().all(|v| v.is_finite())
        });
        letters.sort_by_key(|l| l.range.start);
        Self { text, letters }
    }
    /// Puts spaces and lines between the letters of a page, which a document does not have.
    pub(super) fn from_page(letters: &[Letter]) -> Self {
        let mut out = Self::default();
        // Along the line and across it: from, to.
        let sides = |l: &Letter, (ux, uy): (f64, f64)| {
            let [x0, y0, x1, y1] = l.place;
            let mut along = [f64::MAX, f64::MIN];
            let mut across = [f64::MAX, f64::MIN];
            for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
                let (a, b) = (x * ux + y * uy, y * ux - x * uy);
                along = [along[0].min(a), along[1].max(a)];
                across = [across[0].min(b), across[1].max(b)];
            }
            (along, across)
        };
        let mut before: Option<&Letter> = None;
        // Where a run of letters that are read to the left began.
        let mut run: Option<usize> = None;
        for letter in letters {
            let text = plain(&letter.text);
            if text.is_empty() || letter.place.iter().any(|v| !v.is_finite()) {
                continue;
            }
            let leftward = is_leftward(&text);
            let mut line = false;
            if let Some(b) = before {
                let ((a0, c0), (a1, c1)) = (sides(b, letter.along), sides(letter, letter.along));
                let height = (c0[1] - c0[0]).min(c1[1] - c1[0]).max(1e-6);
                let same = (a0[0] - a1[0]).abs().max((c0[0] - c1[0]).abs()) < 0.12 * height;
                if same && b.text == letter.text {
                    // Drawn twice, to look bold or to have a shadow.
                    continue;
                }
                let turned = b.along.0 * letter.along.0 + b.along.1 * letter.along.1 < 0.7;
                let shared = c0[1].min(c1[1]) - c0[0].max(c1[0]);
                let gap = a1[0] - a0[1];
                let back = a0[0] - a1[1];
                let left = leftward && back > gap;
                let gap = if left { back } else { gap };
                line = turned
                    || shared < 0.35 * height
                    || (gap < -1.5 * height && !left)
                    || gap > 12. * height;
                let spaced = out.text.ends_with([' ', '\n']) || text.starts_with(' ');
                if line {
                    out.end_run(&mut run);
                    while out.text.ends_with(' ')
                        && out
                            .letters
                            .last()
                            .is_none_or(|l| l.range.end < out.text.len())
                    {
                        out.text.pop();
                    }
                    if !out.text.ends_with('\n') {
                        out.text.push('\n');
                    }
                } else if gap > 0.16 * height && !spaced {
                    out.text.push(' ');
                }
            }
            if leftward {
                run = run.or(Some(out.letters.len()));
            } else if !text.trim().is_empty() || line {
                out.end_run(&mut run);
            }
            let [x0, y0, x1, y1] = letter.place.map(|v| v as f32);
            let from = out.text.len();
            out.text.push_str(&text);
            out.letters.push(PdfLetter {
                range: from..out.text.len(),
                rect: Rect::new(x0, y0, x1 - x0, y1 - y0),
            });
            before = Some(letter);
        }
        out.end_run(&mut run);
        out
    }
    /// Many programs write Hebrew and Arabic in the order of the eyes. This turns such a run
    /// into the order of reading.
    fn end_run(&mut self, run: &mut Option<usize>) {
        let Some(from) = run.take() else { return };
        let list = &self.letters[from..];
        let last = list
            .iter()
            .rposition(|l| is_leftward(&self.text[l.range.clone()]));
        let Some(last) = last.filter(|n| *n > 0) else {
            return;
        };
        if list[last].rect.x < list[0].rect.x {
            return;
        }
        let list = &self.letters[from..=from + last];
        let start = list[0].range.start;
        let end = list[last].range.end;
        let mut text = String::new();
        let mut turned = Vec::new();
        let mut after = end;
        for l in list.iter().rev() {
            // The space that was put between two letters stays between them.
            if l.range.end < after {
                text.push_str(&self.text[l.range.end..after]);
            }
            let at = start + text.len();
            text.push_str(&self.text[l.range.clone()]);
            turned.push(PdfLetter {
                range: at..start + text.len(),
                rect: l.rect,
            });
            after = l.range.start;
        }
        self.text.replace_range(start..end, &text);
        self.letters.splice(from..=from + last, turned);
    }

    /// Everything that is written on the page.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// The letters in the order of the text. Spaces that no letter drew are only in the text.
    pub fn letters(&self) -> &[PdfLetter] {
        &self.letters
    }
    /// Where something is written. Small and capital letters are the same, and so is every
    /// space, also the one between two lines.
    pub fn find(&self, what: &str) -> Vec<Range<usize>> {
        let fold = |c: char| c.to_lowercase();
        let what: Vec<char> = what
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .flat_map(fold)
            .collect();
        if what.is_empty() {
            return Vec::new();
        }
        let mut chars: Vec<(char, Range<usize>)> = Vec::new();
        for (at, c) in self.text.char_indices() {
            let range = at..at + c.len_utf8();
            if c.is_whitespace() {
                match chars.last_mut() {
                    Some((' ', last)) => last.end = range.end,
                    _ => chars.push((' ', range)),
                }
            } else {
                chars.extend(fold(c).map(|c| (c, range.clone())));
            }
        }
        let mut out = Vec::new();
        let mut at = 0;
        while at + what.len() <= chars.len() {
            let here = &chars[at..at + what.len()];
            if here.iter().zip(&what).all(|((a, _), b)| a == b) {
                out.push(here[0].1.start..here[what.len() - 1].1.end);
                at += what.len();
            } else {
                at += 1;
            }
        }
        out
    }
    /// The places of a part of the text, one for each line.
    pub fn rects(&self, range: Range<usize>) -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        let first = self.letters.partition_point(|l| l.range.end <= range.start);
        let mut before: Option<&PdfLetter> = None;
        for letter in self.letters[first..]
            .iter()
            .take_while(|l| l.range.start < range.end)
        {
            let line = before.is_none_or(|b| {
                self.text[b.range.end..letter.range.start].contains('\n')
                    || !beside(b.rect, letter.rect)
            });
            match out.last_mut() {
                Some(last) if !line => *last = whole(*last, letter.rect),
                _ => out.push(letter.rect),
            }
            before = Some(letter);
        }
        out
    }
    /// The place in the text that is nearest to a point: in front of a letter or behind it.
    /// `None` when nothing is written.
    pub fn nearest(&self, point: Point) -> Option<usize> {
        let off = |v: f32, from: f32, size: f32| (from - v).max(v - from - size).max(0.);
        let far = |l: &PdfLetter| {
            let r = l.rect;
            // The line counts more than how far along it something is.
            off(point.x, r.x, r.width) + 4. * off(point.y, r.y, r.height)
        };
        let near = self
            .letters
            .iter()
            .min_by(|a, b| far(a).total_cmp(&far(b)))?;
        let left = is_leftward(&self.text[near.range.clone()]);
        let late = point.x > near.rect.x + near.rect.width / 2.;
        Some(if late == left {
            near.range.start
        } else {
            near.range.end
        })
    }
    /// The letter at a point.
    pub fn at(&self, point: Point) -> Option<&PdfLetter> {
        self.letters.iter().find(|l| l.rect.contains(point))
    }
    /// What is written inside of a rectangle, such as that of a link, on one line.
    pub fn under(&self, rect: Rect) -> String {
        let mut out = String::new();
        let mut last = None;
        for letter in self
            .letters
            .iter()
            .filter(|l| rect.contains(l.rect.center()))
        {
            if let Some(end) = last.filter(|end| *end < letter.range.start) {
                if self.text[end..letter.range.start].contains(char::is_whitespace) {
                    out.push(' ');
                }
            }
            out.push_str(&self.text[letter.range.clone()]);
            last = Some(letter.range.end);
        }
        out.trim().to_owned()
    }
    /// The word around a place in the text.
    pub fn word(&self, at: usize) -> Range<usize> {
        let at = self.cut(at);
        let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '’');
        let from = self.text[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| part(*c))
            .last();
        let to = self.text[at..].char_indices().find(|(_, c)| !part(*c));
        from.map_or(at, |(n, _)| n)..to.map_or(self.text.len(), |(n, _)| at + n)
    }
    /// The line around a place in the text.
    pub fn line(&self, at: usize) -> Range<usize> {
        let at = self.cut(at);
        let from = self.text[..at].rfind('\n').map_or(0, |n| n + 1);
        let to = self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |n| at + n);
        from..to
    }
    /// A part of the text.
    pub fn slice(&self, range: Range<usize>) -> &str {
        let (from, to) = (self.cut(range.start), self.cut(range.end));
        &self.text[from..to.max(from)]
    }
    fn cut(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }
}
