//! UTF-8-safe grapheme cluster, word, and line boundary segmentation helpers.
//!
//! All offsets returned by this module are guaranteed valid UTF-8 character and
//! grapheme cluster boundaries in `0..=text.len()`.

use std::ops::Range;

use crate::text::bidi;

/// Clamps `byte_offset` to `0..=text.len()` and walks back to a valid UTF-8
/// character boundary.
#[must_use]
pub fn clamp_to_char_boundary(text: &str, byte_offset: usize) -> usize {
    let mut pos = byte_offset.min(text.len());
    while pos > 0 && !text.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

/// Snaps `byte_offset` to the start of the grapheme cluster containing it
/// (or `text.len()` if `byte_offset >= text.len()`).
#[must_use]
pub fn clamp_to_grapheme_boundary(text: &str, byte_offset: usize) -> usize {
    if byte_offset >= text.len() {
        return text.len();
    }
    let pos = clamp_to_char_boundary(text, byte_offset);
    if pos == 0 {
        return 0;
    }
    let mut cursor = find_safe_grapheme_anchor(text, pos);
    while cursor < text.len() {
        let end = grapheme_cluster_end(text, cursor);
        if end > pos {
            return cursor;
        }
        cursor = end;
    }
    text.len()
}

/// Returns `true` if `byte_offset` lies on a valid grapheme cluster boundary in `text`.
#[must_use]
pub fn is_grapheme_boundary(text: &str, byte_offset: usize) -> bool {
    if byte_offset == 0 || byte_offset == text.len() {
        return true;
    }
    if byte_offset > text.len() || !text.is_char_boundary(byte_offset) {
        return false;
    }
    clamp_to_grapheme_boundary(text, byte_offset) == byte_offset
}

/// Returns the byte offset of the previous grapheme cluster boundary strictly before
/// `byte_offset`, or `0` if already at the start of `text`.
#[must_use]
pub fn prev_grapheme(text: &str, byte_offset: usize) -> usize {
    let target = clamp_to_char_boundary(text, byte_offset);
    if target == 0 {
        return 0;
    }
    // Step back at least one scalar value so `start_probe < text.len()`.
    let prev_char_start = prev_char_boundary(text, target);
    let mut cursor = find_safe_grapheme_anchor(text, prev_char_start);
    let mut last_start = cursor;
    while cursor < target {
        last_start = cursor;
        let end = grapheme_cluster_end(text, cursor);
        if end >= target {
            return last_start;
        }
        cursor = end;
    }
    last_start
}

/// Where the text before `byte_offset` ends after one press of Backspace: at
/// [`prev_grapheme`], or past a Hebrew or Arabic letter that only loses its last mark. Vowel marks
/// are typed one by one, and corrected one by one.
pub(crate) fn backspace(text: &str, byte_offset: usize) -> usize {
    let start = prev_grapheme(text, byte_offset);
    let letter = &text[start..clamp_to_char_boundary(text, byte_offset)];
    match letter.char_indices().next_back() {
        Some((last, _)) if last > 0 && bidi::has_rtl(letter) => start + last,
        _ => start,
    }
}

/// Returns the byte offset of the next grapheme cluster boundary strictly after
/// `byte_offset`, or `text.len()` if already at the end of `text`.
#[must_use]
pub fn next_grapheme(text: &str, byte_offset: usize) -> usize {
    if byte_offset >= text.len() {
        return text.len();
    }
    let start = clamp_to_grapheme_boundary(text, byte_offset);
    grapheme_cluster_end(text, start)
}

/// Returns the byte offset of the start of the previous word before `byte_offset`.
///
/// Skips any immediately preceding whitespace (including newlines), then skips the
/// contiguous run of word or punctuation graphemes before it.
#[must_use]
pub fn prev_word(text: &str, byte_offset: usize) -> usize {
    let end = clamp_to_grapheme_boundary(text, byte_offset);
    // Scan forward from the line holding the last visible character: stepping backwards
    // would walk back through a whole run of flags once per grapheme.
    let visible = text[..end].trim_end_matches(char::is_whitespace).len();
    let mut at = line_start_before(text, visible);
    let mut class = WordClass::Whitespace;
    let mut start = 0;
    while at < end {
        let next = grapheme_cluster_end(text, at);
        let found = classify_grapheme(&text[at..next]);
        if found != class && !matches!(found, WordClass::Whitespace | WordClass::Newline) {
            start = at;
        }
        class = found;
        at = next;
    }
    start
}

/// The byte offset following the last line break before `pos`.
fn line_start_before(text: &str, pos: usize) -> usize {
    text[..pos].rfind(['\n', '\r']).map_or(0, |i| i + 1)
}

/// Returns the byte offset of the end of the next word after `byte_offset`.
///
/// Skips any immediately following whitespace (including newlines), then skips the
/// contiguous run of word or punctuation graphemes after it.
#[must_use]
pub fn next_word(text: &str, byte_offset: usize) -> usize {
    let mut pos = clamp_to_grapheme_boundary(text, byte_offset);
    if pos >= text.len() {
        return text.len();
    }

    // Skip leading whitespace/newlines after the caret.
    while pos < text.len() {
        let next = grapheme_cluster_end(text, pos);
        let class = classify_grapheme(&text[pos..next]);
        if matches!(class, WordClass::Whitespace | WordClass::Newline) {
            pos = next;
        } else {
            break;
        }
    }
    if pos >= text.len() {
        return text.len();
    }

    // Skip the contiguous word or punctuation class run.
    let first_next = grapheme_cluster_end(text, pos);
    let target_class = classify_grapheme(&text[pos..first_next]);
    pos = first_next;

    while pos < text.len() {
        let next = grapheme_cluster_end(text, pos);
        if classify_grapheme(&text[pos..next]) == target_class {
            pos = next;
        } else {
            break;
        }
    }
    pos
}

/// Returns the byte range of the word (or punctuation/whitespace run) containing `byte_offset`.
///
/// Suitable for double-click word selection. When `byte_offset` is at the end of `text`,
/// selects the final word/token before the end.
#[must_use]
pub fn word_range_at(text: &str, byte_offset: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let mut pos = clamp_to_grapheme_boundary(text, byte_offset);
    if pos == text.len() {
        pos = prev_grapheme(text, pos);
    }

    let end = grapheme_cluster_end(text, pos);
    if classify_grapheme(&text[pos..end]) == WordClass::Newline {
        return pos..end;
    }

    // One forward pass over the line: stepping backwards would walk back through a whole
    // run of flags once per grapheme.
    let mut at = line_start_before(text, pos);
    let mut start = at;
    let mut class = None;
    while at < text.len() {
        let next = grapheme_cluster_end(text, at);
        let found = Some(classify_grapheme(&text[at..next]));
        if found != class {
            if at > pos {
                break;
            }
            start = at;
            class = found;
        }
        at = next;
    }
    if class == Some(WordClass::Whitespace) && crate::input::marks::finger() {
        // Nobody aims at a space with a finger, but at the word beside it.
        if start > line_start_before(text, pos) {
            return word_range_at(text, prev_grapheme(text, start));
        }
        if at < text.len() && !text[at..].starts_with(['\n', '\r']) {
            return word_range_at(text, at);
        }
    }
    start..at
}

/// Returns the byte range of the logical line containing `byte_offset`, excluding any
/// trailing `\n` or `\r\n` line terminator.
#[must_use]
pub fn line_range_at(text: &str, byte_offset: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let pos = clamp_to_grapheme_boundary(text, byte_offset);
    let bytes = text.as_bytes();

    // Scan backwards from `pos` for the preceding `\n`.
    let mut start = pos;
    while start > 0 {
        if bytes[start - 1] == b'\n' {
            break;
        }
        start -= 1;
    }

    // Scan forwards from `pos` for `\n` or `\r\n`.
    let mut end = pos;
    while end < bytes.len() {
        if bytes[end] == b'\n' {
            break;
        }
        if bytes[end] == b'\r' {
            if end + 1 < bytes.len() && bytes[end + 1] == b'\n' {
                break;
            }
            break;
        }
        end += 1;
    }

    // If `pos` was right after `\r`? Not possible because clamp_to_grapheme_boundary snaps
    // inside `\r\n` to `\r`. Still guard `start <= end`.
    if end < start {
        end = start;
    }
    start..end
}

/// Counts the number of extended grapheme clusters in `text`.
#[must_use]
pub(crate) fn grapheme_count(text: &str) -> usize {
    let mut count = 0;
    let mut cursor = 0;
    while cursor < text.len() {
        cursor = grapheme_cluster_end(text, cursor);
        count += 1;
    }
    count
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WordClass {
    Word,
    Whitespace,
    Newline,
    Punctuation,
}

fn classify_grapheme(grapheme: &str) -> WordClass {
    let Some(first) = grapheme.chars().next() else {
        return WordClass::Whitespace;
    };
    if first == '\n' || first == '\r' {
        return WordClass::Newline;
    }
    if first.is_whitespace() {
        return WordClass::Whitespace;
    }
    if first.is_alphanumeric() || first == '_' {
        return WordClass::Word;
    }
    WordClass::Punctuation
}

fn prev_char_boundary(text: &str, pos: usize) -> usize {
    let mut p = pos.saturating_sub(1);
    while p > 0 && !text.is_char_boundary(p) {
        p -= 1;
    }
    p
}

/// Finds a guaranteed grapheme cluster boundary `<= pos` (`pos` must be a char boundary
/// with `pos < text.len()`).
fn find_safe_grapheme_anchor(text: &str, pos: usize) -> usize {
    let mut p = pos;
    while p > 0 {
        let Some(curr) = text[p..].chars().next() else {
            break;
        };
        let prev_pos = prev_char_boundary(text, p);
        let Some(prev) = text[prev_pos..p].chars().next() else {
            break;
        };
        if is_guaranteed_break(prev, curr) {
            return p;
        }
        p = prev_pos;
    }
    0
}

/// How many bytes two texts have in common at their start and, of the rest, at their end. No
/// character is cut in two.
pub(crate) fn common_ends(a: &str, b: &str) -> (usize, usize) {
    // Slices are compared in one piece by the machine, so the pieces grow until they differ.
    fn common<'a>(a: &'a [u8], b: &'a [u8], end: bool) -> usize {
        let most = a.len().min(b.len());
        let part = |s: &'a [u8], from: usize, to: usize| {
            if end {
                &s[s.len() - to..s.len() - from]
            } else {
                &s[from..to]
            }
        };
        let (mut same, mut step) = (0, 64);
        while same < most {
            let to = most.min(same + step);
            if part(a, same, to) == part(b, same, to) {
                same = to;
                step *= 2;
            } else if to - same <= 8 {
                break;
            } else {
                step = (to - same) / 2;
            }
        }
        while same < most && part(a, same, same + 1) == part(b, same, same + 1) {
            same += 1;
        }
        same
    }
    let mut head = common(a.as_bytes(), b.as_bytes(), false);
    while !a.is_char_boundary(head) || !b.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = common(&a.as_bytes()[head..], &b.as_bytes()[head..], true);
    while !a.is_char_boundary(a.len() - tail) || !b.is_char_boundary(b.len() - tail) {
        tail -= 1;
    }
    (head, tail)
}

/// The first place in `text` where a letter begins whatever stands before `text`.
pub(crate) fn first_break(text: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    let (_, mut before) = chars.next()?;
    chars.find_map(|(at, c)| {
        let found = is_guaranteed_break(std::mem::replace(&mut before, c), c);
        found.then_some(at)
    })
}

/// Returns `true` when UAX #29 rules guarantee a grapheme boundary between `prev` and `curr`
/// regardless of wider context.
fn is_guaranteed_break(prev: char, curr: char) -> bool {
    if prev == '\n' {
        return true;
    }
    if prev == '\r' {
        return curr != '\n';
    }
    if curr == '\n' || curr == '\r' {
        return true;
    }
    if is_extend(curr)
        || curr == '\u{200D}'
        || is_regional_indicator(curr)
        || is_hangul_v(curr)
        || is_hangul_t(curr)
    {
        return false;
    }
    if prev == '\u{200D}'
        || is_regional_indicator(prev)
        || is_hangul_l(prev)
        || is_hangul_v(prev)
        || is_hangul_lv(prev)
    {
        return false;
    }
    true
}

/// Advances from a known grapheme cluster start `start` to the byte offset immediately
/// following that grapheme cluster.
pub(crate) fn grapheme_cluster_end(text: &str, start: usize) -> usize {
    let mut iter = text[start..].char_indices();
    let Some((_, first)) = iter.next() else {
        return text.len();
    };
    let mut end = start + first.len_utf8();

    // GB3 / GB4: CRLF stays together; bare CR or LF breaks immediately.
    if first == '\r' {
        if let Some((_, '\n')) = iter.next() {
            end += 1;
        }
        return end;
    }
    if first == '\n' {
        return end;
    }

    // GB12 / GB13: pair up Regional Indicator flags.
    if is_regional_indicator(first) {
        if let Some((_, next)) = text[end..].char_indices().next() {
            if is_regional_indicator(next) {
                end += next.len_utf8();
            }
        }
        return consume_trailing_extend_and_zwj(text, end);
    }

    // GB6 / GB7 / GB8: Hangul Jamo composition.
    if is_hangul_l(first) || is_hangul_v(first) || is_hangul_lv(first) || is_hangul_lvt(first) {
        end = consume_hangul_syllable(text, first, end);
        return consume_trailing_extend_and_zwj(text, end);
    }

    consume_trailing_extend_and_zwj(text, end)
}

fn consume_hangul_syllable(text: &str, first: char, mut end: usize) -> usize {
    #[derive(Clone, Copy)]
    enum Stage {
        L,
        VOrLv,
        TOrLvt,
    }

    let mut stage = if is_hangul_l(first) {
        Stage::L
    } else if is_hangul_v(first) || is_hangul_lv(first) {
        Stage::VOrLv
    } else {
        Stage::TOrLvt
    };

    while let Some(next) = text[end..].chars().next() {
        let next_stage = match stage {
            Stage::L => {
                if is_hangul_l(next) {
                    Some(Stage::L)
                } else if is_hangul_v(next) || is_hangul_lv(next) {
                    Some(Stage::VOrLv)
                } else if is_hangul_lvt(next) {
                    Some(Stage::TOrLvt)
                } else {
                    None
                }
            }
            Stage::VOrLv => {
                if is_hangul_v(next) {
                    Some(Stage::VOrLv)
                } else if is_hangul_t(next) {
                    Some(Stage::TOrLvt)
                } else {
                    None
                }
            }
            Stage::TOrLvt => {
                if is_hangul_t(next) {
                    Some(Stage::TOrLvt)
                } else {
                    None
                }
            }
        };

        if let Some(s) = next_stage {
            end += next.len_utf8();
            stage = s;
        } else {
            break;
        }
    }
    end
}

fn consume_trailing_extend_and_zwj(text: &str, mut end: usize) -> usize {
    while let Some(next) = text[end..].chars().next() {
        if next == '\r' || next == '\n' {
            break;
        }
        if is_extend(next) {
            end += next.len_utf8();
            continue;
        }
        if next == '\u{200D}' {
            // Keep the joiner with its base. A letter typed after an unfinished
            // emoji sequence starts a new cluster, even outside ASCII.
            end += next.len_utf8();
            if let Some(joined) = text[end..].chars().next() {
                // Preserve conjuncts in the Indic scripts handled by is_extend.
                if matches!(joined as u32, 0x0900..=0x09FF)
                    || (!joined.is_ascii()
                        && !joined.is_alphanumeric()
                        && !joined.is_whitespace()
                        && !is_rtl_script(joined))
                {
                    end += joined.len_utf8();
                    continue;
                }
            }
            break;
        }
        break;
    }
    end
}

fn is_regional_indicator(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

fn is_hangul_l(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x115F | 0xA960..=0xA97C)
}

fn is_hangul_v(c: char) -> bool {
    matches!(c as u32, 0x1160..=0x11A7 | 0xD7B0..=0xD7C6)
}

fn is_hangul_t(c: char) -> bool {
    matches!(c as u32, 0x11A8..=0x11FF | 0xD7CB..=0xD7FB)
}

fn is_hangul_lv(c: char) -> bool {
    let cp = c as u32;
    (0xAC00..=0xD7A3).contains(&cp) && (cp - 0xAC00) % 28 == 0
}

fn is_hangul_lvt(c: char) -> bool {
    let cp = c as u32;
    (0xAC00..=0xD7A3).contains(&cp) && (cp - 0xAC00) % 28 != 0
}

fn is_extend(c: char) -> bool {
    matches!(
        c as u32,
        // Combining Diacritical Marks & script nonspacing marks
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0900..=0x0903
            | 0x093A..=0x094F
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0981..=0x0983
            | 0x09BC
            | 0x09BE..=0x09C4
            | 0x09C7..=0x09C8
            | 0x09CB..=0x09CD
            | 0x09D7
            | 0x09E2..=0x09E3
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            // Zero-Width Non-Joiner
            | 0x200C
            // Combining Diacritical Marks for Symbols (includes U+20E3 keycap)
            | 0x20D0..=0x20FF
            // CJK / Kana combining marks
            | 0x302A..=0x302F
            | 0x3099..=0x309A
            // Variation Selectors
            | 0xFE00..=0xFE0F
            // Combining Half Marks
            | 0xFE20..=0xFE2F
            // Halfwidth Katakana voiced sound marks
            | 0xFF9E..=0xFF9F
            // Emoji skin-tone modifiers (Fitzpatrick)
            | 0x1F3FB..=0x1F3FF
            // Emoji tag characters (subdivision flags)
            | 0xE0020..=0xE007F
            // Variation Selectors Supplement
            | 0xE0100..=0xE01EF
    ) || is_rtl_script(c) && bidi::is_nonspacing(c)
}

fn is_rtl_script(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFEFC | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}
