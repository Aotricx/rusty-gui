//! How letters of joining scripts stand beside each other, and which script a letter is of.

use super::bidi::is_control;
use super::unicode_tables::{FORMS, JOINING, LAM_ALEF, POINTED};
use crate::shaping::Letter;

/// Scripts written from right to left that the text system sets with the tables of a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Script {
    Hebrew,
    Arabic,
    Syriac,
    Thaana,
    Nko,
    Samaritan,
    Mandaic,
    Adlam,
    /// Any other from right to left.
    Other,
}

impl Script {
    /// How many there are.
    pub(crate) const COUNT: usize = 9;

    /// The script of a character, or `None` for one that other text uses too.
    pub(crate) fn of(c: char) -> Option<Self> {
        Some(match u32::from(c) {
            0x590..=0x5FF | 0xFB1D..=0xFB4F => Self::Hebrew,
            0x61C => return None,
            0x600..=0x6FF
            | 0x750..=0x77F
            | 0x870..=0x8FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFE
            | 0x10EC0..=0x10EFF
            | 0x1EE00..=0x1EEFF => Self::Arabic,
            0x700..=0x74F | 0x860..=0x86F => Self::Syriac,
            0x780..=0x7BF => Self::Thaana,
            0x7C0..=0x7FF => Self::Nko,
            0x800..=0x83F => Self::Samaritan,
            0x840..=0x85F => Self::Mandaic,
            0x1E900..=0x1E95F => Self::Adlam,
            0x10800..=0x10FFF | 0x1E800..=0x1EFFF => Self::Other,
            _ => return None,
        })
    }

    /// Its name in the tables of a font.
    pub(crate) fn tag(self) -> &'static [u8; 4] {
        match self {
            Self::Hebrew => b"hebr",
            Self::Arabic => b"arab",
            Self::Syriac => b"syrc",
            Self::Thaana => b"thaa",
            Self::Nko => b"nko ",
            Self::Samaritan => b"samr",
            Self::Mandaic => b"mand",
            Self::Adlam => b"adlm",
            Self::Other => b"DFLT",
        }
    }

    /// Whether its letters join.
    pub(crate) fn joins(self) -> bool {
        matches!(
            self,
            Self::Arabic | Self::Syriac | Self::Nko | Self::Mandaic | Self::Adlam
        )
    }
}

/// The shape a letter takes from its neighbours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Form {
    #[default]
    Isolated,
    Final,
    Initial,
    Medial,
}

/// How a letter joins, in the order of the generated table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Joining {
    None,
    /// With the letter before it.
    Before,
    /// With the letter after it.
    After,
    Both,
    /// With both, without changing itself.
    Causing,
    /// A mark, which the letters beside it do not notice.
    Transparent,
}

fn joining(c: char) -> Joining {
    let at = JOINING.partition_point(|&entry| entry >> 3 <= u32::from(c));
    match JOINING[at.saturating_sub(1)] & 7 {
        1 => Joining::Before,
        2 => Joining::After,
        3 => Joining::Both,
        4 => Joining::Causing,
        5 => Joining::Transparent,
        _ => Joining::None,
    }
}

fn reaches_back(c: char) -> bool {
    matches!(
        joining(c),
        Joining::Before | Joining::Both | Joining::Causing
    )
}
fn reaches_on(c: char) -> bool {
    matches!(
        joining(c),
        Joining::After | Joining::Both | Joining::Causing
    )
}

/// Whether the letters on both sides of `at` join, marks aside.
pub(crate) fn joined_at(text: &str, at: usize) -> bool {
    let seen = |c: &char| joining(*c) != Joining::Transparent;
    text[..at].chars().rev().find(seen).is_some_and(reaches_on)
        && text[at..].chars().find(seen).is_some_and(reaches_back)
}

/// The form of the letter that starts at `at`.
pub(crate) fn form_at(text: &str, at: usize, c: char) -> Form {
    if joining(c) == Joining::Transparent {
        return Form::Isolated;
    }
    match (joined_at(text, at), joined_at(text, at + c.len_utf8())) {
        (true, true) => Form::Medial,
        (true, false) => Form::Final,
        (false, true) => Form::Initial,
        (false, false) => Form::Isolated,
    }
}

/// Whether `c` sits on the letter before it.
pub(crate) fn is_mark(c: char) -> bool {
    super::bidi::is_nonspacing(c)
}

/// The order in which the marks of a letter are put on it. Fonts count on it, whatever the order
/// they were typed in: first what belongs to the letter, then what doubles it, then vowels.
fn order(c: char) -> u8 {
    match c {
        // Hebrew.
        '\u{5C1}' => 10,
        '\u{5C2}' => 11,
        '\u{5BC}' => 12,
        '\u{5BF}' => 13,
        '\u{5B9}' | '\u{5BA}' => 14,
        '\u{5B1}' => 15,
        '\u{5B2}' => 16,
        '\u{5B3}' => 17,
        '\u{5B5}' => 18,
        '\u{5B6}' => 19,
        '\u{5B7}' => 20,
        '\u{5B8}' | '\u{5C7}' => 21,
        '\u{5B0}' => 22,
        '\u{5B4}' => 23,
        '\u{5BB}' => 24,
        '\u{5BD}' => 25,
        // Arabic.
        '\u{653}'..='\u{655}'
        | '\u{658}'
        | '\u{6DC}'
        | '\u{6E3}'
        | '\u{6E7}'
        | '\u{6E8}'
        | '\u{8CA}'..='\u{8CF}'
        | '\u{8D3}'
        | '\u{8F3}' => 1,
        '\u{651}' => 27,
        '\u{64B}' | '\u{8F0}' => 28,
        '\u{64C}' | '\u{8F1}' => 29,
        '\u{64D}' | '\u{8F2}' => 30,
        '\u{618}' | '\u{64E}' => 31,
        '\u{619}' | '\u{64F}' => 32,
        '\u{61A}' | '\u{650}' => 33,
        '\u{652}' => 34,
        '\u{670}' => 35,
        _ => 230,
    }
}

/// Puts marks in the order fonts expect and unites a letter with its hamza where the font has
/// the pair as one glyph. The same for Hebrew points when the font cannot place them.
pub(crate) fn compose(letters: &mut Vec<Letter>, places_marks: bool, has: impl Fn(char) -> bool) {
    for group in letters.chunk_by_mut(|_, next| is_mark(next.ch)) {
        let marks = usize::from(!is_mark(group[0].ch));
        group[marks..].sort_by_key(|l| order(l.ch));
    }
    let mut at = 1;
    while at < letters.len() {
        let whole = match (letters[at - 1].ch, letters[at].ch) {
            ('\u{627}', '\u{653}') => '\u{622}',
            ('\u{627}', '\u{654}') => '\u{623}',
            ('\u{648}', '\u{654}') => '\u{624}',
            ('\u{627}', '\u{655}') => '\u{625}',
            ('\u{64A}', '\u{654}') => '\u{626}',
            ('\u{6D5}', '\u{654}') => '\u{6C0}',
            ('\u{6C1}', '\u{654}') => '\u{6C2}',
            ('\u{6D2}', '\u{654}') => '\u{6D3}',
            (letter, mark) if !places_marks => pointed(letter, mark),
            _ => '\0',
        };
        if whole != '\0' && letters[at - 1].part == letters[at].part && has(whole) {
            letters[at - 1].ch = whole;
            letters.remove(at);
        } else {
            at += 1;
        }
    }
}

fn pointed(letter: char, mark: char) -> char {
    let pair = [letter, mark].map(|c| u16::try_from(u32::from(c)).unwrap_or(0));
    POINTED
        .binary_search_by_key(&pair, |row| [row.0, row.1])
        .ok()
        .and_then(|at| char::from_u32(POINTED[at].2.into()))
        .unwrap_or('\0')
}

/// Replaces letters by the characters Unicode has for their joined forms, for a font that knows
/// no other way.
pub(crate) fn present(letters: &mut Vec<Letter>, has: impl Fn(char) -> bool) {
    let known = |code: u16| char::from_u32(code.into()).filter(|&c| code != 0 && has(c));
    let mut at = 0;
    while at < letters.len() {
        let Letter { ch, form, .. } = letters[at];
        let here = at;
        at += 1;
        let Ok(code) = u16::try_from(u32::from(ch)) else {
            continue;
        };
        // Lam and alef are one shape.
        if code == 0x644 && matches!(form, Form::Initial | Form::Medial) {
            let next = (at..letters.len()).find(|&i| !is_mark(letters[i].ch));
            let pair = next.and_then(|next| {
                let alef = LAM_ALEF
                    .iter()
                    .find(|row| u32::from(row.0) == u32::from(letters[next].ch))?;
                let code = if form == Form::Initial {
                    alef.1
                } else {
                    alef.2
                };
                Some((next, known(code)?))
            });
            if let Some((next, whole)) = pair {
                letters[here].ch = whole;
                letters[here].through = letters[next].through;
                letters.remove(next);
                continue;
            }
        }
        if let Ok(row) = FORMS.binary_search_by_key(&code, |row| row.0) {
            let row = FORMS[row];
            let code = match form {
                Form::Isolated => row.1,
                Form::Final => row.2,
                Form::Initial => row.3,
                Form::Medial => row.4,
            };
            if let Some(c) = known(code) {
                letters[here].ch = c;
            }
        }
    }
}

/// Whether `c` leaves no trace of its own in a word.
pub(crate) fn is_invisible(c: char) -> bool {
    is_control(c) || matches!(c, '\u{200B}' | '\u{FE00}'..='\u{FE0F}' | '\u{34F}')
}
