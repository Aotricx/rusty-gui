//! The order in which mixed left-to-right and right-to-left text is read: the Unicode
//! Bidirectional Algorithm ([UAX #9](https://www.unicode.org/reports/tr9/)).
//!
//! Text is always stored, edited, copied and read aloud in the order it is spoken. Only drawing
//! and pointing go by the order of the eyes, which [`Paragraph`] works out. The text system does
//! this by itself: [`TextLayout`](super::TextLayout) and
//! [`Canvas::draw_text`](crate::Canvas::draw_text) need no help.

use std::borrow::Cow;
use std::ops::Range;

use super::arabic::joined_at;
use super::segmentation::grapheme_cluster_end;
use super::unicode_tables::{BIDI, BRACKETS, MIRRORED};

/// The side a paragraph starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Direction {
    /// As in Latin text.
    #[default]
    LeftToRight,
    /// As in Hebrew and Arabic text.
    RightToLeft,
}

impl Direction {
    /// Whether this is [`Self::RightToLeft`].
    #[must_use]
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::RightToLeft)
    }

    const fn level(self) -> u8 {
        self as u8
    }
}

/// Bidirectional character types, in the order of the generated table and with the names of the
/// standard.
#[allow(clippy::upper_case_acronyms)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Class {
    L,
    R,
    AL,
    EN,
    ES,
    ET,
    AN,
    CS,
    NSM,
    BN,
    B,
    S,
    WS,
    ON,
    LRE,
    LRO,
    RLE,
    RLO,
    PDF,
    LRI,
    RLI,
    FSI,
    PDI,
}
use Class::{
    AL, AN, B, BN, CS, EN, ES, ET, FSI, L, LRE, LRI, LRO, NSM, ON, PDF, PDI, R, RLE, RLI, RLO, S,
    WS,
};

const CLASSES: [Class; 23] = [
    L, R, AL, EN, ES, ET, AN, CS, NSM, BN, B, S, WS, ON, LRE, LRO, RLE, RLO, PDF, LRI, RLI, FSI,
    PDI,
];

fn class_of(c: char) -> Class {
    if c.is_ascii_alphabetic() {
        return L;
    }
    let at = BIDI.partition_point(|&entry| entry >> 5 <= u32::from(c));
    let entry = BIDI[at.saturating_sub(1)];
    CLASSES[(entry & 31) as usize]
}

impl Class {
    /// Characters that rule X9 takes out of the text.
    fn is_removed(self) -> bool {
        matches!(self, LRE | LRO | RLE | RLO | PDF | BN)
    }
    fn opens_isolate(self) -> bool {
        matches!(self, LRI | RLI | FSI)
    }
    /// The "NI" of the rules: characters without a direction of their own.
    fn is_neutral(self) -> bool {
        matches!(self, B | S | WS | ON | LRI | RLI | FSI | PDI)
    }
    /// The direction this class lends to neutral characters beside it.
    fn side(self) -> Option<Class> {
        match self {
            L => Some(L),
            R | EN | AN => Some(R),
            _ => None,
        }
    }
}

const fn side_of(level: u8) -> Class {
    if level % 2 == 0 { L } else { R }
}

/// Whether any of `text` can run from right to left. Text for which this is false is laid out
/// without the algorithm; the answer costs one look at every byte.
#[must_use]
pub fn has_rtl(text: &str) -> bool {
    let bytes = text.as_bytes();
    let begins = |at: usize| {
        let next = |n: usize| bytes.get(at + n).copied().unwrap_or(0);
        match next(0) {
            0xD6 => next(1) >= 0x90,
            0xD7..=0xDF => true,
            0xE0 => (0xA0..=0xA3).contains(&next(1)),
            // The marks and controls that ask for this direction.
            0xE2 => match next(1) {
                0x80 => matches!(next(2), 0x8F | 0xAB | 0xAE),
                0x81 => next(2) == 0xA7,
                _ => false,
            },
            0xEF => match next(1) {
                0xAC => next(2) >= 0x9D,
                0xAD..=0xB7 => true,
                0xB9 => next(2) >= 0xB0,
                0xBA => true,
                0xBB => next(2) != 0xBF,
                _ => false,
            },
            0xF0 => matches!((next(1), next(2)), (0x90, 0xA0..) | (0x9E, 0xA0..)),
            _ => false,
        }
    };
    // Every such character starts with a byte from 0xD6 on, but not with one of 0xE3 to 0xEE.
    // Latin, Greek and most Chinese, Japanese and Korean text has no other, so that eight bytes
    // are ruled out at once.
    let words = bytes.chunks_exact(8);
    let rest = bytes.len() - words.remainder().len();
    for (n, word) in words.enumerate() {
        let word = word.iter().rfold(0, |all, &b| all << 8 | u64::from(b));
        // The high bit of every byte that is not less than `least`.
        let from = |least: u64| {
            const ONES: u64 = u64::MAX / 0xFF;
            ((word & (ONES * 0x7F)) + ONES * (0x100 - least)) & word & (ONES * 0x80)
        };
        let mut found = from(0xD6);
        if found != 0 {
            found &= !from(0xE3) | from(0xEF);
            while found != 0 {
                if begins(n * 8 + found.trailing_zeros() as usize / 8) {
                    return true;
                }
                found &= found - 1;
            }
        }
    }
    (rest..bytes.len()).any(begins)
}

/// The direction of a paragraph: that of its first letter, left to right when it has none.
#[must_use]
pub fn direction(paragraph: &str) -> Direction {
    if has_rtl(paragraph) {
        first_strong(paragraph.chars().map(class_of), false)
    } else {
        Direction::LeftToRight
    }
}

/// The direction of the first letter of `text`, if it has one.
pub(crate) fn strong(text: &str) -> Option<Direction> {
    let found = text.chars().find_map(|c| match class_of(c) {
        L => Some(Direction::LeftToRight),
        R | AL => Some(Direction::RightToLeft),
        _ => None,
    });
    // Rare controls can take a letter out of the count.
    found.map(|plain| {
        if has_rtl(text) {
            direction(text)
        } else {
            plain
        }
    })
}

/// Rules P2 and P3. `inside` an isolate, the end of that isolate ends the search.
fn first_strong(classes: impl Iterator<Item = Class>, inside: bool) -> Direction {
    let mut depth = 0_usize;
    for class in classes {
        match class {
            LRI | RLI | FSI => depth += 1,
            PDI if depth == 0 && inside => break,
            PDI => depth = depth.saturating_sub(1),
            L if depth == 0 => return Direction::LeftToRight,
            R | AL if depth == 0 => return Direction::RightToLeft,
            _ => {}
        }
    }
    Direction::LeftToRight
}

/// Part of a line that runs in one direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelRun {
    /// UTF-8 bytes of the paragraph.
    pub range: Range<usize>,
    /// Embedding level: odd ones run from right to left.
    pub level: u8,
}

impl LevelRun {
    /// Whether the run reads from right to left.
    #[must_use]
    pub const fn is_rtl(&self) -> bool {
        self.level % 2 == 1
    }
}

/// The embedding levels of one paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paragraph {
    direction: Direction,
    /// One for every byte.
    levels: Vec<u8>,
}

/// Deepest embedding the algorithm follows.
const MAX_DEPTH: u8 = 125;
/// Brackets that may be open at once.
const MAX_BRACKETS: usize = 63;

impl Paragraph {
    /// Resolves the levels of `text`, one paragraph without line breaks. Without a `direction` the
    /// first letter decides.
    #[must_use]
    pub fn new(text: &str, direction: Option<Direction>) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let classes: Vec<Class> = chars.iter().map(|&c| class_of(c)).collect();
        let direction = direction.unwrap_or_else(|| first_strong(classes.iter().copied(), false));
        let resolved = resolve(&chars, &classes, direction.level());
        let mut levels = Vec::with_capacity(text.len());
        for (c, level) in chars.iter().zip(resolved) {
            levels.resize(levels.len() + c.len_utf8(), level);
        }
        Self { direction, levels }
    }

    /// The side the paragraph starts from.
    #[must_use]
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// The level of the character at `byte`, or that of the paragraph past its end.
    #[must_use]
    pub fn level_at(&self, byte: usize) -> u8 {
        let base = self.direction.level();
        self.levels.get(byte).copied().unwrap_or(base)
    }

    /// The parts of the paragraph `text` that run in one direction, in the order they are read,
    /// each of whole letters with their marks.
    pub(crate) fn parts(&self, text: &str) -> Vec<LevelRun> {
        let mut parts: Vec<LevelRun> = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let end = grapheme_cluster_end(text, at);
            let level = self.level_at(at);
            match parts.last_mut() {
                Some(part) if part.level == level => part.range.end = end,
                _ => parts.push(LevelRun {
                    range: at..end,
                    level,
                }),
            }
            at = end;
        }
        parts
    }

    /// The parts of `line`, a range of the paragraph `text` that is shown on one line, from the
    /// left edge to the right one. Returns no runs for an invalid UTF-8 range.
    #[must_use]
    pub fn runs(&self, text: &str, line: Range<usize>) -> Vec<LevelRun> {
        // Rule L1: white space at the end of a line goes to the end the paragraph has.
        let Some(slice) = text.get(line.clone()) else {
            return Vec::new();
        };
        let shown = slice
            .trim_end_matches(|c: char| {
                let class = class_of(c);
                class.is_removed() || class.opens_isolate() || matches!(class, WS | PDI | S | B)
            })
            .len();
        let tail = line.start + shown;
        let base = self.direction.level();
        let mut runs: Vec<LevelRun> = Vec::new();
        for at in line {
            let level = if at < tail { self.level_at(at) } else { base };
            match runs.last_mut() {
                Some(run) if run.level == level => run.range.end = at + 1,
                _ => runs.push(LevelRun {
                    range: at..at + 1,
                    level,
                }),
            }
        }
        // Rule L2.
        let highest = runs.iter().map(|r| r.level).max().unwrap_or(0);
        for level in (1..=highest).rev() {
            for part in runs.chunk_by_mut(|a, b| (a.level >= level) == (b.level >= level)) {
                if part[0].level >= level {
                    part.reverse();
                }
            }
        }
        runs
    }
}

fn resolve(chars: &[char], original: &[Class], base: u8) -> Vec<u8> {
    let mut classes = original.to_vec();
    // BD9: what closes each isolate, and whether a PDI closes one.
    let mut closed_by = vec![None; classes.len()];
    let mut closes = vec![false; classes.len()];
    let mut open = Vec::new();
    for (i, class) in original.iter().enumerate() {
        if class.opens_isolate() {
            open.push(i);
        } else if *class == PDI {
            if let Some(from) = open.pop() {
                closed_by[from] = Some(i);
                closes[i] = true;
            }
        }
    }

    let explicit = explicit(&mut classes, original, base);
    let mut levels = explicit.clone();

    // X9 and BD13: level runs of what is left, joined across isolates.
    let kept: Vec<usize> = (0..original.len())
        .filter(|&i| !original[i].is_removed())
        .collect();
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut run_of = vec![0; original.len()];
    for (k, &i) in kept.iter().enumerate() {
        if k == 0 || explicit[kept[k - 1]] != explicit[i] {
            runs.push(k..k);
        }
        run_of[i] = runs.len() - 1;
        if let Some(run) = runs.last_mut() {
            run.end = k + 1;
        }
    }
    let mut sequence = Vec::new();
    for first in 0..runs.len() {
        if closes[kept[runs[first].start]] {
            continue;
        }
        sequence.clear();
        let mut run = runs[first].clone();
        loop {
            sequence.extend_from_slice(&kept[run.clone()]);
            match closed_by[kept[run.end - 1]] {
                Some(at) => run = runs[run_of[at]].clone(),
                None => break,
            }
        }
        let level = explicit[sequence[0]];
        let before = runs[first].start.checked_sub(1);
        let before = before.map_or(base, |k| explicit[kept[k]]);
        let after = if original[kept[run.end - 1]].opens_isolate() {
            base
        } else {
            kept.get(run.end).map_or(base, |&i| explicit[i])
        };
        let edges = [before, after].map(|beside| side_of(level.max(beside)));
        resolve_sequence(chars, original, &mut classes, &sequence, level, edges);
        for &i in &sequence {
            levels[i] += match (level % 2, classes[i]) {
                (0, R) => 1,
                (0, AN | EN) => 2,
                (1, L | AN | EN) => 1,
                _ => 0,
            };
        }
    }

    // L1 for separators, which holds however the paragraph is broken into lines. Characters taken
    // out by X9 go with the one before them.
    let mut resets = false;
    for i in (0..levels.len()).rev() {
        match original[i] {
            S | B => resets = true,
            WS | LRI | RLI | FSI | PDI => {}
            class if class.is_removed() => {}
            _ => resets = false,
        }
        if resets {
            levels[i] = base;
        }
    }
    let mut previous = base;
    for (level, class) in levels.iter_mut().zip(original) {
        if class.is_removed() {
            *level = previous;
        }
        previous = *level;
    }
    levels
}

/// Rules X1 to X8.
fn explicit(classes: &mut [Class], original: &[Class], base: u8) -> Vec<u8> {
    struct Status {
        level: u8,
        forced: Option<Class>,
        isolate: bool,
    }
    let mut stack = vec![Status {
        level: base,
        forced: None,
        isolate: false,
    }];
    let (mut lost_isolates, mut lost_embeddings, mut isolates) = (0_usize, 0_usize, 0_usize);
    let mut levels = vec![base; original.len()];
    for i in 0..original.len() {
        let class = original[i];
        let (level, forced) = stack.last().map_or((base, None), |s| (s.level, s.forced));
        // The least greater level of the wanted side.
        let deeper = |rtl: bool| {
            if (level % 2 == 1) == rtl {
                level + 2
            } else {
                level + 1
            }
        };
        match class {
            LRE | LRO | RLE | RLO => {
                let new = deeper(matches!(class, RLE | RLO));
                if new <= MAX_DEPTH && lost_isolates == 0 && lost_embeddings == 0 {
                    stack.push(Status {
                        level: new,
                        forced: match class {
                            LRO => Some(L),
                            RLO => Some(R),
                            _ => None,
                        },
                        isolate: false,
                    });
                } else if lost_isolates == 0 {
                    lost_embeddings += 1;
                }
            }
            LRI | RLI | FSI => {
                levels[i] = level;
                classes[i] = forced.unwrap_or(class);
                // Looking ahead only while an isolate can still open keeps this linear.
                let fits = lost_isolates == 0 && lost_embeddings == 0;
                let new = deeper(match class {
                    FSI => fits && first_strong(original[i + 1..].iter().copied(), true).is_rtl(),
                    _ => class == RLI,
                });
                if new <= MAX_DEPTH && fits {
                    isolates += 1;
                    stack.push(Status {
                        level: new,
                        forced: None,
                        isolate: true,
                    });
                } else {
                    lost_isolates += 1;
                }
            }
            PDI => {
                if lost_isolates > 0 {
                    lost_isolates -= 1;
                } else if isolates > 0 {
                    lost_embeddings = 0;
                    while stack.pop().is_some_and(|s| !s.isolate) {}
                    isolates -= 1;
                }
                let (level, forced) = stack.last().map_or((base, None), |s| (s.level, s.forced));
                levels[i] = level;
                classes[i] = forced.unwrap_or(class);
            }
            PDF => {
                if lost_isolates > 0 {
                } else if lost_embeddings > 0 {
                    lost_embeddings -= 1;
                } else if stack.len() > 1 && stack.last().is_some_and(|s| !s.isolate) {
                    stack.pop();
                }
            }
            B | BN => {}
            _ => {
                levels[i] = level;
                classes[i] = forced.unwrap_or(class);
            }
        }
    }
    levels
}

/// Rules W1 to N2 for one isolating run sequence of `level` between `edges`.
fn resolve_sequence(
    chars: &[char],
    original: &[Class],
    classes: &mut [Class],
    sequence: &[usize],
    level: u8,
    edges: [Class; 2],
) {
    let own = side_of(level);
    // W1.
    let mut previous = edges[0];
    for &i in sequence {
        if classes[i] == NSM {
            classes[i] = if previous.opens_isolate() || previous == PDI {
                ON
            } else {
                previous
            };
        }
        previous = classes[i];
    }
    // W2 and W3.
    let mut strong = edges[0];
    for &i in sequence {
        match classes[i] {
            L | R | AL => strong = classes[i],
            EN if strong == AL => classes[i] = AN,
            _ => {}
        }
        if classes[i] == AL {
            classes[i] = R;
        }
    }
    // W4.
    for w in sequence.windows(3) {
        let (before, at, after) = (classes[w[0]], w[1], classes[w[2]]);
        if before == after && matches!((classes[at], before), (ES | CS, EN) | (CS, AN)) {
            classes[at] = before;
        }
    }
    // W5 and W6.
    let mut k = 0;
    while k < sequence.len() {
        let from = k;
        while k < sequence.len() && classes[sequence[k]] == ET {
            k += 1;
        }
        if from == k {
            k += 1;
            continue;
        }
        let number = |k: usize| sequence.get(k).is_some_and(|&i| classes[i] == EN);
        let class = if from > 0 && number(from - 1) || number(k) {
            EN
        } else {
            ON
        };
        for &i in &sequence[from..k] {
            classes[i] = class;
        }
    }
    // W7.
    let mut strong = edges[0];
    for &i in sequence {
        match classes[i] {
            ES | CS => classes[i] = ON,
            L | R => strong = classes[i],
            EN if strong == L => classes[i] = L,
            _ => {}
        }
    }
    brackets(chars, original, classes, sequence, own, edges[0]);
    // N1 and N2.
    let mut before = edges[0];
    let mut k = 0;
    while k < sequence.len() {
        let class = classes[sequence[k]];
        if !class.is_neutral() {
            before = class.side().unwrap_or(before);
            k += 1;
            continue;
        }
        let from = k;
        while k < sequence.len() && classes[sequence[k]].is_neutral() {
            k += 1;
        }
        let after = sequence.get(k).and_then(|&i| classes[i].side());
        let side = if before == after.unwrap_or(edges[1]) {
            before
        } else {
            own
        };
        for &i in &sequence[from..k] {
            classes[i] = side;
        }
    }
}

/// Rule N0.
fn brackets(
    chars: &[char],
    original: &[Class],
    classes: &mut [Class],
    sequence: &[usize],
    own: Class,
    start: Class,
) {
    let mut open: Vec<(char, usize)> = Vec::new();
    let mut pairs = Vec::new();
    for (k, &i) in sequence.iter().enumerate() {
        if classes[i] != ON {
            continue;
        }
        match bracket(chars[i]) {
            Some(Bracket::Opens(closing)) => {
                if open.len() == MAX_BRACKETS {
                    break;
                }
                open.push((closing, k));
            }
            Some(Bracket::Closes(closing)) => {
                if let Some(at) = open.iter().rposition(|&(c, _)| c == closing) {
                    pairs.push((open[at].1, k));
                    open.truncate(at);
                }
            }
            None => {}
        }
    }
    pairs.sort_unstable();
    // The strong side before the bracket in question, carried along.
    let (mut before, mut seen) = (start, 0);
    for (from, to) in pairs {
        while seen < from {
            before = classes[sequence[seen]].side().unwrap_or(before);
            seen += 1;
        }
        let mut other = false;
        let mut same = false;
        for &i in &sequence[from + 1..to] {
            match classes[i].side() {
                Some(side) if side == own => {
                    same = true;
                    break;
                }
                Some(_) => other = true,
                None => {}
            }
        }
        let side = if same {
            own
        } else if other {
            // The inside goes the other way: with the text before it, or the paragraph.
            before
        } else {
            continue;
        };
        for k in [from, to] {
            classes[sequence[k]] = side;
            for &i in sequence[k + 1..]
                .iter()
                .take_while(|&&i| original[i] == NSM)
            {
                classes[i] = side;
            }
        }
    }
}

enum Bracket {
    /// Holds what closes it.
    Opens(char),
    Closes(char),
}

fn bracket(c: char) -> Option<Bracket> {
    // The angle brackets that exist twice are one kind.
    let c = match c {
        '\u{2329}' => '\u{3008}',
        '\u{232A}' => '\u{3009}',
        c => c,
    };
    let code = u16::try_from(u32::from(c)).ok()?;
    BRACKETS.iter().find_map(|&(from, to)| {
        if from == code {
            char::from_u32(to.into()).map(Bracket::Opens)
        } else {
            (to == code).then_some(Bracket::Closes(c))
        }
    })
}

/// The character that is drawn for `c` in text from right to left, such as `)` for `(`.
#[must_use]
pub fn mirrored(c: char) -> char {
    u16::try_from(u32::from(c))
        .ok()
        .and_then(|code| {
            let at = MIRRORED
                .binary_search_by_key(&code, |&(from, _)| from)
                .ok()?;
            char::from_u32(MIRRORED[at].1.into())
        })
        .unwrap_or(c)
}

/// Whether `c` only steers the order or the joining of the letters around it.
pub(crate) fn is_control(c: char) -> bool {
    is_direction(c) || matches!(c, '\u{200C}' | '\u{200D}')
}

/// Whether `c` sits on the character before it.
pub(crate) fn is_nonspacing(c: char) -> bool {
    class_of(c) == NSM
}

/// `range` of `text`, which runs in one direction there, as a text that reads the same on its
/// own: it keeps the direction, and letters at its ends keep the form their neighbours gave them.
pub(crate) fn alone(text: &str, range: Range<usize>, rtl: bool) -> Cow<'_, str> {
    let part = &text[range.clone()];
    if !rtl && !has_rtl(part) {
        return Cow::Borrowed(part);
    }
    let (mut same, mut other, mut controls) = (false, false, false);
    for c in part.chars() {
        match class_of(c) {
            L => (same, other) = (same | !rtl, other | rtl),
            R | AL => (same, other) = (same | rtl, other | !rtl),
            // Numbers run from left to right, whatever is around them.
            EN | AN => other |= rtl,
            _ => controls |= is_direction(c),
        }
    }
    let [before, after] = [range.start, range.end].map(|at| joined_at(text, at));
    if same && !other && !controls && !before && !after {
        return Cow::Borrowed(part);
    }
    let (mark, force) = if rtl {
        ('\u{200F}', "\u{202E}")
    } else {
        ('\u{200E}', "\u{202D}")
    };
    let mut out = String::with_capacity(part.len() + 16);
    out.push(mark);
    if other {
        out.push_str(force);
    }
    if before {
        out.push('\u{200D}');
    }
    out.extend(part.chars().filter(|&c| !is_direction(c)));
    if after {
        out.push('\u{200D}');
    }
    if other {
        out.push('\u{202C}');
        // White space at the end stays inside.
        out.push(mark);
    }
    Cow::Owned(out)
}

/// `line`, cut out of a paragraph that starts from `side`, as a text that starts from there too.
pub(crate) fn on_side(line: &str, side: Direction) -> String {
    let mark = if side.is_rtl() {
        '\u{200F}'
    } else {
        '\u{200E}'
    };
    format!("{mark}{line}")
}

/// Whether `c` only changes the direction of the text around it.
fn is_direction(c: char) -> bool {
    let class = class_of(c);
    class.opens_isolate()
        || matches!(class, LRE | LRO | RLE | RLO | PDF | PDI)
        || matches!(c, '\u{200E}' | '\u{200F}' | '\u{61C}')
}
