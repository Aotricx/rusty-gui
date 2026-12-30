use super::*;
use std::{cell::RefCell, collections::HashMap};
mod input;
mod math;
mod view;
use math::column;
type Number = Result<f64, &'static str>;
struct Cells {
    raw: Rows,
    width: usize,
    cache: RefCell<HashMap<Pos, Number>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Cell(Pos),
    Fill,
    Formula,
    More,
    Left,
    Right,
    UpPage,
    DownPage,
    Undo,
}
/// Number presentation, independent of the stored formula.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum SheetFormat {
    /// Use the sheet default.
    #[default]
    General,
    /// Two places.
    Decimal,
    /// Percentage.
    Percent,
    /// Dollar amount.
    Currency,
}
use SheetFormat as Format;
struct Change {
    at: Pos,
    text: String,
    format: Format,
}
struct Transaction {
    changes: Vec<Change>,
    rows: usize,
    cols: usize,
    cursor: Pos,
}
/// Editable worksheet with dependency evaluation, range fill, clipboard and transaction undo.
pub struct FormulaSheet {
    data: Cells,
    hits: Hits<Action>,
    cursor: Pos,
    anchor: Pos,
    first: Pos,
    room: Pos,
    fill: Option<Pos>,
    formats: HashMap<Pos, Format>,
    styled: HashMap<usize, bool>,
    formatter: Option<NumberFormatter>,
    edits: Vec<Pos>,
    history: Vec<Transaction>,
    bar: R,
    completion: R,
    body: R,
}
fn address((i, k): Pos) -> String {
    format!("{}{}", column(k), i + 1)
}
fn range(a: Pos, b: Pos) -> (Pos, Pos) {
    ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)))
}
fn points((a, b): (Pos, Pos)) -> impl Iterator<Item = Pos> {
    (a.0..=b.0).flat_map(move |r| (a.1..=b.1).map(move |k| (r, k)))
}
desk!(FormulaSheet);
impl FormulaSheet {
    /// Indices of the last transaction's cells, including number format changes.
    /// Read once after each input, including undo.
    pub fn take_edits(&mut self) -> Vec<(usize, usize)> {
        std::mem::take(&mut self.edits)
    }
    /// Create from raw strings. Formulas start with an equals sign.
    pub fn new(
        rows: impl IntoIterator<Item = impl IntoIterator<Item = impl Into<String>>>,
    ) -> Self {
        let raw = records(rows);
        let width = raw.iter().map(Vec::len).max().unwrap_or_default();
        Self {
            data: Cells {
                raw,
                width,
                cache: RefCell::default(),
            },
            hits: Hits::new(),
            cursor: (0, 0),
            anchor: (0, 0),
            first: (0, 0),
            room: (1, 1),
            fill: None,
            formats: HashMap::new(),
            styled: HashMap::new(),
            formatter: None,
            edits: vec![],
            history: vec![],
            bar: R::ZERO,
            completion: R::ZERO,
            body: R::ZERO,
        }
    }
    /// Emphasize a zero-based row of column headings.
    pub fn with_heading_row(mut self, row: usize) -> Self {
        self.styled.insert(row, false);
        self
    }
    /// Emphasize a zero-based totals row with a rule above it.
    pub fn with_total_row(mut self, row: usize) -> Self {
        self.styled.insert(row, true);
        self
    }
    /// Override the general display format without changing the precision used in formulas.
    pub fn with_number_formatter(
        mut self,
        format: impl Fn(f64) -> String + Send + Sync + 'static,
    ) -> Self {
        self.formatter = Some(Box::new(format));
        self
    }
    /// Presentation of a cell, also for cells with no value.
    pub fn cell_format(&self, row: usize, column: usize) -> SheetFormat {
        self.formats
            .get(&(row, column))
            .copied()
            .unwrap_or_default()
    }
    /// Restore saved presentation without creating an undo entry.
    pub fn set_cell_format(&mut self, row: usize, column: usize, format: SheetFormat) {
        self.formats.insert((row, column), format);
    }
    /// Raw cells, including formulas.
    pub fn rows(&self) -> &[Vec<String>] {
        &self.data.raw
    }
    /// Evaluated text for a zero-based cell, with any selected number format.
    pub fn result(&self, row: usize, col: usize) -> String {
        let p = (row, col);
        let val = self.data.value(p);
        let Ok(n) = val.parse::<f64>() else {
            return val;
        };
        match self.formats.get(&p) {
            Some(Format::Currency) => format!("${n:.2}"),
            Some(Format::Percent) => format!("{:.1}%", n * 100.),
            Some(Format::Decimal) => format!("{n:.2}"),
            _ => match &self.formatter {
                Some(format) => format(n),
                None if val.contains('.') => decimal(n),
                None => val,
            },
        }
    }
    /// Display a skeleton until loading completes.
    pub fn set_loading(&mut self, v: bool) {
        self.hits.loading = v
    }
    /// Raw selection as tab-separated rows. Formulas are preserved.
    pub fn tsv(&self) -> String {
        let (a, b) = range(self.cursor, self.anchor);
        (a.0..=b.0)
            .map(|r| {
                (a.1..=b.1)
                    .map(|k| self.data.raw((r, k)))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// Paste from the active cell, growing the worksheet to preserve every value.
    pub fn paste(&mut self, tsv: &str) {
        let mut values = vec![];
        let mut end = self.cursor;
        for (i, line) in tsv
            .strip_suffix('\n')
            .unwrap_or(tsv)
            .split('\n')
            .enumerate()
        {
            for (k, text) in line.trim_end_matches('\r').split('\t').enumerate() {
                let p = (self.cursor.0 + i, self.cursor.1 + k);
                end.0 = p.0;
                end.1 = end.1.max(p.1);
                values.push(self.change(p, text.into()))
            }
        }
        self.commit(values);
        self.anchor = end
    }
    fn change(&self, at: Pos, text: String) -> Change {
        Change {
            at,
            text,
            format: self.formats.get(&at).copied().unwrap_or_default(),
        }
    }
    fn commit(&mut self, values: Vec<Change>) {
        let mut tr = Transaction {
            changes: vec![],
            rows: self.data.raw.len(),
            cols: self.data.width,
            cursor: self.cursor,
        };
        for Change { at, text, format } in values {
            if at.0 >= self.data.raw.len() {
                self.data.raw.resize(at.0 + 1, vec![])
            }
            self.data.width = self.data.width.max(at.1 + 1);
            let old = self.data.write(at, text);
            let prev = self.formats.insert(at, format).unwrap_or_default();
            tr.changes.push(Change {
                at,
                text: old,
                format: prev,
            })
        }
        if !tr.changes.is_empty() {
            self.edits = tr.changes.iter().map(|c| c.at).collect();
            self.history.push(tr)
        }
    }
    fn undo(&mut self) {
        if let Some(tr) = self.history.pop() {
            self.edits = tr.changes.iter().map(|c| c.at).collect();
            for v in tr.changes {
                self.data.write(v.at, v.text);
                self.formats.insert(v.at, v.format);
            }
            self.data.width = tr.cols;
            self.data.raw.truncate(tr.rows);
            for row in &mut self.data.raw {
                row.truncate(tr.cols)
            }
            self.select(tr.cursor, false)
        }
    }
    fn select(&mut self, p: Pos, extend: bool) {
        let p = (
            p.0.min(
                self.data
                    .raw
                    .len()
                    .max(self.first.0 + self.room.0)
                    .saturating_sub(1),
            ),
            p.1.min(
                self.data
                    .width
                    .max(self.first.1 + self.room.1)
                    .saturating_sub(1),
            ),
        );
        self.cursor = p;
        if !extend {
            self.anchor = p
        }
        self.first.0 = self
            .first
            .0
            .min(p.0)
            .max((p.0 + 1).saturating_sub(self.room.0));
        self.first.1 = self
            .first
            .1
            .min(p.1)
            .max((p.1 + 1).saturating_sub(self.room.1))
    }
    fn spread(&mut self, to: Pos) {
        let (a, b) = range(self.cursor, self.anchor);
        let (lo, hi) = range(a, to);
        let hi = (hi.0.max(b.0), hi.1.max(b.1));
        let size = (b.0 - a.0 + 1, b.1 - a.1 + 1);
        let mut changes = vec![];
        for p in points((lo, hi)) {
            if p.0 >= a.0 && p.0 <= b.0 && p.1 >= a.1 && p.1 <= b.1 {
                continue;
            }
            let source = (
                a.0 + (p.0 as isize - a.0 as isize).rem_euclid(size.0 as isize) as usize,
                a.1 + (p.1 as isize - a.1 as isize).rem_euclid(size.1 as isize) as usize,
            );
            let mut v = self.change(source, self.data.translated(source, p));
            v.at = p;
            changes.push(v)
        }
        self.commit(changes);
        self.anchor = lo;
        self.cursor = hi
    }
    fn suggestion(&self) -> Option<String> {
        let raw = self.hits.editor.as_ref()?.value();
        if !raw.starts_with('=') {
            return None;
        }
        let word = raw.rsplit(|ch: char| !ch.is_ascii_alphabetic()).next()?;
        let op = ["SUM", "AVERAGE", "MIN", "MAX", "COUNT"]
            .into_iter()
            .find(|op| !word.is_empty() && op.starts_with(&word.to_ascii_uppercase()))?;
        Some(format!("{}{op}(", &raw[..raw.len() - word.len()]))
    }
}
