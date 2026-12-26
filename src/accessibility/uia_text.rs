//! How a piece of text grows and moves for UI Automation, counted in characters.
use super::words::{Piece, Words};

/// What a client moves a range by, `TextUnit` of UI Automation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    /// A letter, a word or a line.
    Piece(Piece),
    /// All there is. Pages and changes of format are not told apart.
    All,
}

impl Unit {
    /// The unit with the raw `TextUnit` value.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) const fn from_raw(raw: i32) -> Option<Self> {
        match raw {
            0 => Some(Self::Piece(Piece::Char)),
            2 => Some(Self::Piece(Piece::Word)),
            // A paragraph ends where a line of the text does.
            3 | 4 => Some(Self::Piece(Piece::Line)),
            1 | 5 | 6 => Some(Self::All),
            _ => None,
        }
    }
}

/// A range between two characters. A text that became shorter pulls it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
}

impl Span {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn within(self, words: &Words) -> Self {
        let end = self.end.min(words.chars.len());
        Self {
            start: self.start.min(end),
            end,
        }
    }

    /// The whole `unit` that the start is in.
    pub(crate) fn enclosing(self, words: &Words, unit: Unit) -> Self {
        around(words, self.start, unit)
    }

    /// Moves by `count` units and says by how many it was possible. A range with words in it
    /// covers one unit afterwards, one without stays a place between two characters.
    pub(crate) fn moved(self, words: &Words, unit: Unit, count: i32) -> (Self, i32) {
        if count == 0 {
            return (self, 0);
        }
        if self.start == self.end {
            let (start, went) = step(words, self.start, unit, count);
            return (Self { start, end: start }, went);
        }
        let mut start = around(words, self.start, unit).start;
        let mut went = 0;
        for _ in 0..count.unsigned_abs() {
            let (next, by) = step(words, start, unit, count.signum());
            let beyond = around(words, next, unit);
            // Behind the last unit there is nothing to cover, except an empty last line.
            let line = unit == Unit::Piece(Piece::Line);
            if by == 0 || count > 0 && beyond.start == beyond.end && !line {
                break;
            }
            start = next;
            went += by;
        }
        (around(words, start, unit), went)
    }

    /// Moves only the start or the end. The other one is pushed along where they would cross.
    pub(crate) fn stretched(
        self,
        words: &Words,
        at_end: bool,
        unit: Unit,
        count: i32,
    ) -> (Self, i32) {
        let (to, went) = step(
            words,
            if at_end { self.end } else { self.start },
            unit,
            count,
        );
        (self.with(at_end, to), went)
    }

    /// The range with its start or end at `to`.
    pub(crate) fn with(self, at_end: bool, to: usize) -> Self {
        if at_end {
            Self {
                start: self.start.min(to),
                end: to,
            }
        } else {
            Self {
                start: to,
                end: self.end.max(to),
            }
        }
    }

    /// The first or last place in the range where `text` stands.
    pub(crate) fn find(
        self,
        words: &Words,
        text: &str,
        last: bool,
        any_case: bool,
    ) -> Option<Self> {
        let wanted: Vec<char> = text.chars().collect();
        let same = |a: char, b: char| a == b || any_case && a.to_lowercase().eq(b.to_lowercase());
        let hit = |start: &usize| {
            let here = &words.chars[*start..start + wanted.len()];
            here.iter().zip(&wanted).all(|(a, b)| same(*a, *b))
        };
        let end = self.end.checked_sub(wanted.len())?;
        if wanted.is_empty() || end < self.start {
            return None;
        }
        let mut places = self.start..=end;
        let start = if last {
            places.rev().find(hit)
        } else {
            places.find(hit)
        }?;
        Some(Self {
            start,
            end: start + wanted.len(),
        })
    }
}

fn around(words: &Words, at: usize, unit: Unit) -> Span {
    let found = match unit {
        Unit::Piece(piece) => words.around(at, piece),
        Unit::All => 0..words.chars.len(),
    };
    Span {
        start: found.start,
        end: found.end,
    }
}

/// The boundary `count` units after `at`, or before it, and how many it really went.
fn step(words: &Words, mut at: usize, unit: Unit, count: i32) -> (usize, i32) {
    let mut went = 0;
    for _ in 0..count.unsigned_abs() {
        let here = around(words, at, unit);
        let next = if count > 0 {
            here.end
        } else if at > here.start {
            here.start
        } else {
            around(words, at.saturating_sub(1), unit).start
        };
        if next == at {
            break;
        }
        at = next;
        went += count.signum();
    }
    (at, went)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAR: Unit = Unit::Piece(Piece::Char);
    const WORD: Unit = Unit::Piece(Piece::Word);
    const LINE: Unit = Unit::Piece(Piece::Line);

    fn text(words: &Words, span: Span) -> String {
        words.chars[span.start..span.end].iter().collect()
    }

    /// Narrator takes the place of the caret, grows it to a letter, word or line and reads that.
    #[test]
    fn a_caret_reads_its_letter_word_and_line() {
        let words = Words::new("Grüße aus\nBergen\n", None, false);
        for (at, unit, says) in [
            (2, CHAR, "ü"),
            (2, WORD, "Grüße "),
            (2, LINE, "Grüße aus\n"),
            (10, CHAR, "B"),
            (12, LINE, "Bergen\n"),
            // The empty last line.
            (17, LINE, ""),
            (3, Unit::All, "Grüße aus\nBergen\n"),
        ] {
            let caret = Span { start: at, end: at };
            assert_eq!(text(&words, caret.enclosing(&words, unit)), says, "{at}");
        }
    }

    /// The keys of Narrator for the next and the previous piece.
    #[test]
    fn a_range_goes_on_by_pieces_and_stops_at_the_ends() {
        let words = Words::new("one two\nthree", None, false);
        let first = Span::default().enclosing(&words, WORD);
        let (next, went) = first.moved(&words, WORD, 1);
        assert_eq!((text(&words, next).as_str(), went), ("two\n", 1));
        let (last, went) = first.moved(&words, WORD, 9);
        assert_eq!((text(&words, last).as_str(), went), ("three", 2));
        assert_eq!(last.moved(&words, WORD, 1), (last, 0));
        let (back, went) = last.moved(&words, LINE, -1);
        assert_eq!((text(&words, back).as_str(), went), ("one two\n", -1));
        // A place between two letters stays one.
        let caret = Span { start: 0, end: 0 };
        assert_eq!(caret.moved(&words, CHAR, 3), (Span { start: 3, end: 3 }, 3));
        let (all, _) = caret.stretched(&words, true, Unit::All, 1);
        assert_eq!(text(&words, all), "one two\nthree");
        let (pushed, _) = first.stretched(&words, true, Unit::All, -1);
        assert_eq!(pushed, Span { start: 0, end: 0 });
    }

    #[test]
    fn words_are_found_from_both_ends() {
        let words = Words::new("Rain, sun, rain", None, false);
        let all = Span::default().enclosing(&words, Unit::All);
        let at = |last, any| all.find(&words, "rain", last, any).map(|s| s.start);
        assert_eq!(at(false, true), Some(0));
        assert_eq!(at(false, false), Some(11));
        assert_eq!(at(true, true), Some(11));
        assert_eq!(all.find(&words, "snow and more snow", false, true), None);
    }
}
