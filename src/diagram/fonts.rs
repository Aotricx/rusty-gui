//! The fonts of text in a drawing, how wide it is and where its lines break.

use crate::FontWeight;
use crate::font::{self, FamilyId, FontRole, FontStyle};
use std::ops::Range;
use std::sync::OnceLock;

/// The font of text in a drawing. Excalidraw's own font files are not here: text uses the closest
/// one the computer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagramFont {
    /// Looks written by hand.
    Hand,
    /// The font of the app.
    Normal,
    /// Every letter is as wide as the others.
    Code,
}

/// Handwriting that systems come with, the closest to Excalidraw's first.
const HANDS: [&str; 13] = [
    "Excalifont",
    "Virgil",
    "Chalkboard SE",
    "Chalkboard",
    "Segoe Print",
    "Ink Free",
    "Comic Neue",
    "Comic Relief",
    "Patrick Hand",
    "Humor Sans",
    "Purisa",
    "Comic Sans MS",
    "Noteworthy",
];
static HAND: OnceLock<Option<FamilyId>> = OnceLock::new();

/// Finds the handwriting font on a worker, so that the first drawing does not wait for it. An app
/// with drawings calls it when it starts.
pub fn prepare_fonts() {
    if HAND.get().is_none() {
        // Without a worker the first drawing looks for it.
        let _ = std::thread::Builder::new()
            .name("diagram-fonts".into())
            .spawn(|| {
                hand();
            });
    }
}
fn hand() -> Option<FamilyId> {
    *HAND.get_or_init(|| {
        HANDS
            .iter()
            .find_map(|name| font::load_named_family(name).ok())
    })
}

impl DiagramFont {
    /// Every font, in the order of the panel.
    pub const ALL: [Self; 3] = [Self::Hand, Self::Normal, Self::Code];
    /// The font for the `fontFamily` of a scene.
    #[must_use]
    pub fn of(family: i64) -> Self {
        match family {
            2 | 6 | 7 | 9 => Self::Normal,
            3 | 8 => Self::Code,
            _ => Self::Hand,
        }
    }
    /// The `fontFamily` that a scene stores.
    #[must_use]
    pub fn family(self) -> i64 {
        match self {
            Self::Hand => 5,
            Self::Normal => 6,
            Self::Code => 8,
        }
    }
    /// Its name for people.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Hand => "Hand-drawn",
            Self::Normal => "Normal",
            Self::Code => "Code",
        }
    }
    /// The families to name in an exported SVG.
    pub(super) fn css(self) -> &'static str {
        match self {
            Self::Hand => {
                "Excalifont, Virgil, 'Chalkboard SE', 'Segoe Print', 'Comic Neue', cursive"
            }
            Self::Normal => "Nunito, Helvetica, Arial, sans-serif",
            Self::Code => "'Comic Shanns', Cascadia, Menlo, Consolas, monospace",
        }
    }
    /// Measures, shapes and draws text in this font while `f` runs.
    pub(super) fn wear<R>(self, f: impl FnOnce() -> R) -> R {
        match (self, matches!(self, Self::Hand).then(hand).flatten()) {
            (_, Some(family)) => font::with_family(family, FontStyle::Normal, f),
            (Self::Code, _) => font::with_text_style(FontRole::Mono, FontStyle::Normal, f),
            _ => f(),
        }
    }
}

/// Text of one element: its font and size.
#[derive(Clone, Copy)]
pub(super) struct Letters {
    pub font: DiagramFont,
    pub size: f32,
}
impl Letters {
    pub fn of(e: &super::Element) -> Self {
        Self {
            font: DiagramFont::of(e.font_family),
            size: e.font_size as f32,
        }
    }
    /// Width of one line.
    pub fn width(self, line: &str) -> f64 {
        let measure = || font::measure_text(line, self.size, FontWeight::Regular).width;
        f64::from(self.font.wear(measure))
    }
    /// The letter of `line` nearest to `x`.
    pub fn letter_at(self, line: &str, x: f64) -> usize {
        let hit = || font::hit_test_x(line, x as f32, self.size, FontWeight::Regular);
        self.font.wear(hit)
    }
    /// Where the lines of `text` begin and end, in letters, when a line may be `room` wide. A
    /// space at the end of a full line belongs to no line, as a line break does.
    pub fn lines(self, text: &str, room: Option<f64>) -> Vec<Range<usize>> {
        let mut out = vec![];
        let mut at = 0;
        for line in text.split('\n') {
            let letters: Vec<char> = line.chars().collect();
            match room {
                Some(room) if self.width(line) > room => {
                    self.wrap(&letters, room, |r| out.push(at + r.start..at + r.end));
                }
                _ => out.push(at..at + letters.len()),
            }
            at += letters.len() + 1;
        }
        out
    }
    fn wrap(self, letters: &[char], room: f64, mut line: impl FnMut(Range<usize>)) {
        let fits = |r: Range<usize>| {
            let text: String = letters[r].iter().collect();
            self.width(&text) <= room
        };
        let mut start = 0;
        while start < letters.len() {
            // Whole words while they fit.
            let mut end = start;
            let mut next = start;
            while next < letters.len() {
                let word = (next + 1..letters.len())
                    .find(|&i| letters[i] == ' ')
                    .unwrap_or(letters.len());
                if !fits(start..word) {
                    break;
                }
                end = word;
                next = word;
            }
            if end == start {
                // A word wider than the shape is broken where it has to be.
                end = start + 1;
                while end < letters.len() && letters[end] != ' ' && fits(start..end + 1) {
                    end += 1;
                }
            }
            line(start..end);
            start = end;
            if letters.get(start) == Some(&' ') {
                start += 1;
                if start == letters.len() {
                    line(start..start);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_break_where_the_shape_ends_and_long_ones_are_cut() {
        let letters = Letters {
            font: DiagramFont::Normal,
            size: 20.,
        };
        let text = "one two three\nfour";
        let shown = |room: Option<f64>| -> Vec<String> {
            let all: Vec<char> = text.chars().collect();
            let lines = letters.lines(text, room);
            lines.into_iter().map(|r| all[r].iter().collect()).collect()
        };
        assert_eq!(shown(None), ["one two three", "four"]);
        let room = letters.width("one two") + 1.;
        assert_eq!(shown(Some(room)), ["one two", "three", "four"]);
        let narrow = letters.width("thr") + 0.5;
        let cut = shown(Some(narrow));
        assert!(cut.len() > 5, "{cut:?}");
        assert!(cut.iter().all(|l| letters.width(l) <= narrow), "{cut:?}");
        // Not even a letter fits: one each, and it ends.
        assert_eq!(shown(Some(0.)).len(), 15);
    }
}
