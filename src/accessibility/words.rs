//! The words of a field, a label or a terminal as a reader on Linux or Windows goes
//! through them: counted in characters, with the piece around a place and the smallest change between two frames.
use std::ops::Range;

/// The words of one element with its caret and selection, all in characters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Words {
    pub(crate) chars: Vec<char>,
    pub(crate) caret: usize,
    /// Empty without a selection.
    pub(crate) selection: Range<usize>,
}

/// The piece of text a client asks for around a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Piece {
    Char,
    Word,
    Sentence,
    Line,
}

impl Piece {
    /// `AtspiTextGranularity`.
    pub(crate) const fn from_granularity(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Char),
            1 => Some(Self::Word),
            2 => Some(Self::Sentence),
            // A paragraph ends where a line of the text does.
            3 | 4 => Some(Self::Line),
            _ => None,
        }
    }
    /// `AtspiTextBoundaryType`, the older way to ask for the same.
    pub(crate) const fn from_boundary(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Char),
            1 | 2 => Some(Self::Word),
            3 | 4 => Some(Self::Sentence),
            5 | 6 => Some(Self::Line),
            _ => None,
        }
    }
}

/// The part of `text` around the character `at` that is one misspelled word, or that has none, and
/// which of both. All in characters.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn spelled(
    text: &str,
    wrong: &[crate::spelling::Misspelling],
    at: usize,
) -> (Range<usize>, bool) {
    let count = |byte: usize| text.char_indices().take_while(|(i, _)| *i < byte).count();
    let mut start = 0;
    for word in wrong {
        let word = count(word.range.start)..count(word.range.end);
        if at < word.start {
            return (start..word.start, false);
        }
        if at < word.end {
            return (word, true);
        }
        start = word.end;
    }
    (start..text.chars().count(), false)
}

impl Words {
    /// `text` with a selection in UTF-8 bytes. The caret stands at its start if `backwards`.
    pub(crate) fn new(text: &str, selected: Option<Range<usize>>, backwards: bool) -> Self {
        let count = |byte: usize| {
            text.char_indices()
                .take_while(|(at, _)| *at < byte.min(text.len()))
                .count()
        };
        let chars: Vec<char> = text.chars().collect();
        let selection = selected.map_or(chars.len()..chars.len(), |s| count(s.start)..count(s.end));
        Self {
            caret: if backwards {
                selection.start
            } else {
                selection.end
            },
            selection,
            chars,
        }
    }

    /// The characters from `start` up to `end`, which is the end of the text when negative.
    pub(crate) fn part(&self, start: i32, end: i32) -> String {
        let end = usize::try_from(end).map_or(self.chars.len(), |e| e.min(self.chars.len()));
        let start = usize::try_from(start).unwrap_or(0).min(end);
        self.chars[start..end].iter().collect()
    }

    /// The byte of the character at `offset`.
    pub(crate) fn byte(&self, offset: usize) -> usize {
        self.chars.iter().take(offset).map(|c| c.len_utf8()).sum()
    }

    /// The `piece` around `offset`. It takes the spaces or the line break behind it along, so
    /// the pieces follow each other without a gap. Behind the last character there is none, but
    /// the last line is still the one the caret stands in.
    pub(crate) fn around(&self, offset: usize, piece: Piece) -> Range<usize> {
        let (c, len) = (&self.chars, self.chars.len());
        let at = offset.min(len);
        let begins = |i: usize| match piece {
            Piece::Char => true,
            Piece::Word => {
                let word = |c: char| c.is_alphanumeric() || c == '_';
                // An apostrophe within a word belongs to it.
                let inner = |i: usize| {
                    matches!(c[i], '\'' | '’')
                        && i > 0
                        && word(c[i - 1])
                        && c.get(i + 1).is_some_and(|n| word(*n))
                };
                let part = |i: usize| word(c[i]) || inner(i);
                !c[i].is_whitespace() && !(part(i) && part(i - 1))
            }
            Piece::Sentence => {
                let mut end = i;
                while end > 0 && c[end - 1].is_whitespace() {
                    end -= 1;
                }
                !c[i].is_whitespace()
                    && (c[end..i].contains(&'\n')
                        || end < i && end > 0 && matches!(c[end - 1], '.' | '!' | '?' | '…' | '。'))
            }
            Piece::Line => c[i - 1] == '\n',
        };
        if at == len && piece != Piece::Line {
            return len..len;
        }
        let start = (1..=at)
            .rev()
            .find(|i| *i < len && begins(*i) || *i == len && c[len - 1] == '\n')
            .unwrap_or(0);
        let end = (start + 1..len).find(|i| begins(*i)).unwrap_or(len);
        start..end.max(start)
    }

    /// The `piece` before or after the one around `offset`.
    pub(crate) fn beside(&self, offset: usize, piece: Piece, after: bool) -> Range<usize> {
        let here = self.around(offset, piece);
        if after {
            if here.end < self.chars.len() {
                self.around(here.end, piece)
            } else {
                here.end..here.end
            }
        } else if here.start > 0 {
            self.around(here.start - 1, piece)
        } else {
            0..0
        }
    }

    /// Which of how many lines `offset` is in.
    pub(crate) fn line(&self, offset: usize) -> (usize, usize) {
        let breaks = |c: &[char]| c.iter().filter(|c| **c == '\n').count();
        let before = breaks(&self.chars[..offset.min(self.chars.len())]);
        (before, breaks(&self.chars) + 1)
    }

    /// What was taken out of `self` and what came in to make `new`: each a place and the
    /// characters there, in this order.
    ///
    /// On a `screen`, lines that leave at the top while others come in below are just that. Seen
    /// as one long text, everything between the first and the last line would be new.
    pub(crate) fn changes(&self, new: &Self, screen: bool) -> Vec<(bool, usize, String)> {
        let (old, new) = (&self.chars[..], &new.chars[..]);
        let mut out = Vec::new();
        let mut from = 0;
        if screen {
            from = scrolled(old, new);
            if from > 0 {
                out.push((false, 0, old[..from].iter().collect()));
            }
        }
        let old = &old[from..];
        let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(new[head..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let (gone, came) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
        if !gone.is_empty() {
            out.push((false, head, gone.iter().collect()));
        }
        if !came.is_empty() {
            out.push((true, head, came.iter().collect()));
        }
        out
    }
}

/// How many characters at the top of `old` moved out of sight on the way to `new`.
fn scrolled(old: &[char], new: &[char]) -> usize {
    let same = |from: usize| {
        let run = old[from..].iter().zip(new).take_while(|(a, b)| a == b);
        run.count()
    };
    let (mut best, mut most) = (0, same(0));
    if most == old.len() {
        return 0;
    }
    for (at, _) in old.iter().enumerate().filter(|(_, c)| **c == '\n') {
        let run = same(at + 1);
        // At least one whole line has to be found again.
        if run > most && (new[..run].contains(&'\n') || at + 1 + run == old.len()) {
            (best, most) = (at + 1, run);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Words {
        Words::new(text, None, false)
    }
    fn said(text: &str, at: usize, piece: Piece) -> String {
        let w = words(text);
        let r = w.around(at, piece);
        w.chars[r].iter().collect()
    }

    #[test]
    fn a_reader_gets_the_character_word_sentence_and_line_it_stands_on() {
        let text = "Don't stop. Übung macht\nden Meister!";
        assert_eq!(said(text, 0, Piece::Char), "D");
        assert_eq!(said(text, 2, Piece::Word), "Don't ");
        assert_eq!(said(text, 12, Piece::Word), "Übung ");
        assert_eq!(said(text, 13, Piece::Sentence), "Übung macht\n");
        assert_eq!(said(text, 3, Piece::Sentence), "Don't stop. ");
        assert_eq!(said(text, 23, Piece::Line), "Don't stop. Übung macht\n");
        assert_eq!(said(text, 99, Piece::Line), "den Meister!");
        assert_eq!(said("one\n", 4, Piece::Line), "");
        assert_eq!(said("one\n\ntwo", 4, Piece::Line), "\n");
        assert_eq!(said("", 0, Piece::Line), "");
        assert_eq!(said("a", 1, Piece::Char), "");
        let w = words("one two three");
        assert_eq!(w.beside(5, Piece::Word, true), 8..13);
        assert_eq!(w.beside(5, Piece::Word, false), 0..4);
        assert_eq!(w.beside(0, Piece::Word, false), 0..0);
    }

    #[test]
    fn only_what_was_typed_or_printed_is_news() {
        let table = [
            ("Helo", "Hello", false, vec![(true, 3, "l")]),
            ("Hello", "Hell", false, vec![(false, 4, "o")]),
            ("a b", "a c", false, vec![(false, 2, "b"), (true, 2, "c")]),
            // A full screen moves up by a line.
            (
                "one\ntwo\n$ ls",
                "two\n$ ls\nfile\n$",
                true,
                vec![(false, 0, "one\n"), (true, 8, "\nfile\n$")],
            ),
        ];
        for (old, new, screen, want) in table {
            let got = words(old).changes(&words(new), screen);
            let got: Vec<_> = got.iter().map(|(i, at, t)| (*i, *at, t.as_str())).collect();
            assert_eq!(got, want, "{old:?} to {new:?}");
        }
    }
}
