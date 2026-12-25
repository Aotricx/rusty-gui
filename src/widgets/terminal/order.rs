//! The order in which the cells of a row are seen when some hold letters from right to left.

use crate::terminal::Cell;
use crate::text::Direction;
use crate::text::arabic::Script;
use crate::text::bidi::{self, Paragraph};
use std::ops::Range;

/// Programs count cells from the left in the order of the text, so the places here only change
/// what is drawn and pointed at. A row starts on the left, like the prompt.
pub(super) struct RowOrder {
    /// The cell of the program seen at each place, and the place of each cell.
    cells: Vec<usize>,
    places: Vec<usize>,
    text: String,
    /// Where each cell begins in `text`, with the end of the last one.
    starts: Vec<usize>,
    rtl: Vec<bool>,
}

impl RowOrder {
    /// `None` when every cell is seen where it is.
    pub(super) fn new<'a>(row: &[Cell], cluster: impl Fn(&Cell) -> &'a str) -> Option<Self> {
        if !row.iter().any(|c| Script::of(c.ch).is_some()) {
            return None;
        }
        let mut text = String::with_capacity(row.len());
        let mut starts = Vec::with_capacity(row.len() + 1);
        for cell in row {
            starts.push(text.len());
            if cell.width > 0 {
                text.push(cell.ch);
                text.push_str(cluster(cell));
            }
        }
        starts.push(text.len());
        let paragraph = Paragraph::new(&text, Some(Direction::LeftToRight));
        let mut cells = Vec::with_capacity(row.len());
        let mut rtl = vec![false; row.len()];
        for run in paragraph.runs(&text, 0..text.len()) {
            let first = starts.partition_point(|&s| s < run.range.start);
            let last = starts[..row.len()].partition_point(|&s| s < run.range.end);
            let from = cells.len();
            cells.extend((first..last).filter(|&i| row[i].width > 0));
            if run.is_rtl() {
                cells[from..].reverse();
                rtl[first..last].fill(true);
            }
        }
        // The second half of a wide letter stays right of the first.
        let cells: Vec<usize> = (cells.into_iter())
            .flat_map(|i| {
                let end = (i + 1..row.len()).find(|&j| row[j].width > 0);
                i..end.unwrap_or(row.len())
            })
            .collect();
        if cells.len() != row.len() {
            return None;
        }
        let mut places = vec![0; row.len()];
        for (place, &cell) in cells.iter().enumerate() {
            places[cell] = place;
        }
        Some(Self {
            cells,
            places,
            text,
            starts,
            rtl,
        })
    }

    pub(super) fn cell_at(&self, place: usize) -> usize {
        self.cells.get(place).copied().unwrap_or(place)
    }

    pub(super) fn place_of(&self, cell: usize) -> usize {
        self.places.get(cell).copied().unwrap_or(cell)
    }

    /// The character to draw for `ch` in `cell`: brackets open to the other side in text from
    /// right to left.
    pub(super) fn shown(&self, cell: usize, ch: char) -> char {
        if self.rtl.get(cell) == Some(&true) {
            bidi::mirrored(ch)
        } else {
            ch
        }
    }

    /// The letters that join, from the one at `place` on to the right: the places they take and
    /// what to draw there as one word. `same` says whether a cell looks like the first.
    pub(super) fn word(
        &self,
        place: usize,
        row: &[Cell],
        same: impl Fn(&Cell) -> bool,
    ) -> Option<(Range<usize>, String)> {
        let joins = |place: usize| {
            let cell = *self.cells.get(place)?;
            let script = Script::of(row[cell].ch)?;
            (self.rtl[cell] && script.joins() && same(&row[cell])).then_some(cell)
        };
        let last = joins(place)?;
        let mut end = place + 1;
        let mut first = last;
        while let Some(cell) = joins(end) {
            first = cell;
            end += 1;
        }
        let range = self.starts[first]..self.starts[last + 1];
        Some((
            place..end,
            bidi::alone(&self.text, range, true).into_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str) -> Vec<Cell> {
        text.chars()
            .map(|ch| Cell {
                ch,
                ..Cell::default()
            })
            .collect()
    }

    #[test]
    fn letters_from_right_to_left_change_places_and_the_rest_stays() {
        assert!(RowOrder::new(&row("ls -la"), |_| "").is_none());
        let cells = row("ls (שלום) 12  ");
        let order = RowOrder::new(&cells, |_| "").unwrap();
        let seen: String = (0..cells.len())
            .map(|p| cells[order.cell_at(p)].ch)
            .collect();
        assert_eq!(seen, "ls (םולש) 12  ");
        for cell in 0..cells.len() {
            assert_eq!(order.cell_at(order.place_of(cell)), cell);
        }
        let cells = row("سلام عليكم");
        let order = RowOrder::new(&cells, |_| "").unwrap();
        let (places, word) = order.word(0, &cells, |_| true).unwrap();
        assert_eq!((places, word.as_str()), (0..5, "عليكم"));
    }
}
