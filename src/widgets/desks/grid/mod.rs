use super::*;
use std::collections::HashSet;
mod input;
mod view;
/// Interpretation of a grid column. Progress uses percentages and dates use ISO day strings.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    /// Free-form text.
    #[default]
    Text,
    /// Decimal measure.
    Number,
    /// Calendar date.
    Date,
    /// Category badge.
    Status,
    /// Completion percentage.
    Progress,
    /// Name and initials.
    Person,
    /// Boolean flag.
    Check,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Title(usize),
    Menu(usize),
    Grip(usize),
    Cell(Pos),
    Band(usize),
    Card(usize),
    Field(usize),
    Back,
    Previous,
    Next,
    Options,
    ClearFilter,
    Apply,
    Cancel,
}
enum Line {
    Group(String, usize, Vec<f64>),
    Row(usize),
}
#[derive(Default)]
struct Position {
    offset: P,
    body: R,
    row: f32,
    pin: f32,
    cards: bool,
    limit: P,
}
/// Virtualized records with source-stable editing, column operations and rectangular selection.
pub struct DataGrid {
    hits: Hits<Part>,
    headers: Vec<String>,
    rows: Rows,
    kinds: Vec<CellKind>,
    statuses: Categories,
    formatter: Option<NumberFormatter>,
    order: Vec<usize>,
    widths: Vec<f32>,
    pin: usize,
    sort: Option<(usize, bool)>,
    group: Option<usize>,
    filter: Option<(usize, String)>,
    fold: HashSet<String>,
    lines: Vec<Line>,
    visible: Vec<usize>,
    cursor: Pos,
    anchor: Pos,
    active: usize,
    resize: f32,
    layout: Position,
    detail: bool,
    phone_page: usize,
    filtering: bool,
    changed: bool,
    edit_at: Option<Pos>,
    choice: Option<Pos>,
    undo: Vec<(Pos, String)>,
    stats: (usize, f64),
    reveal: bool,
}
desk!(DataGrid);
impl DataGrid {
    /// Supply headers and rows in original order.
    pub fn new(
        headers: impl IntoIterator<Item = impl Into<String>>,
        rows: impl IntoIterator<Item = impl IntoIterator<Item = impl Into<String>>>,
    ) -> Self {
        let headers = strings(headers);
        let n = headers.len();
        let mut g = Self {
            hits: Hits::new(),
            headers,
            rows: records(rows),
            statuses: Categories::default(),
            formatter: None,
            kinds: vec![CellKind::Text; n],
            order: (0..n).collect(),
            widths: vec![0.; n],
            pin: usize::from(n > 1),
            sort: None,
            group: None,
            filter: None,
            fold: HashSet::new(),
            lines: vec![],
            visible: vec![],
            cursor: (0, 0),
            anchor: (0, 0),
            active: 0,
            resize: 0.,
            layout: Position::default(),
            detail: false,
            phone_page: 0,
            filtering: false,
            changed: false,
            edit_at: None,
            choice: None,
            undo: vec![],
            stats: (0, 0.),
            reveal: true,
        };
        g.rebuild();
        g
    }
    /// Column types in source order.
    pub fn with_kinds(mut self, kinds: impl IntoIterator<Item = CellKind>) -> Self {
        for (dst, v) in self.kinds.iter_mut().zip(kinds) {
            *dst = v
        }
        let badges: Vec<_> = self
            .kinds
            .iter()
            .enumerate()
            .filter_map(|(k, kind)| (*kind == CellKind::Status).then_some(k))
            .collect();
        if !badges.is_empty() {
            for row in &self.rows {
                for &k in &badges {
                    if let Some(value) = row.get(k) {
                        self.statuses.add(value)
                    }
                }
            }
        }
        self.rebuild();
        self
    }
    /// Choose a theme data palette index for a badge, overriding first-appearance order.
    pub fn with_status_color(mut self, value: &str, index: usize) -> Self {
        self.statuses.assign(value, index);
        self
    }
    /// Set the number display for cells and aggregates. Editors and TSV keep the source strings.
    pub fn with_number_formatter(
        mut self,
        format: impl Fn(f64) -> String + Send + Sync + 'static,
    ) -> Self {
        self.formatter = Some(Box::new(format));
        self
    }
    fn number(&self, v: f64) -> String {
        self.formatter
            .as_ref()
            .map_or_else(|| grouped(&decimal(v)), |format| format(v))
    }
    fn display(&self, r: usize, k: usize) -> String {
        let v = self.value(r, k);
        match self.kinds[self.order[k]] {
            CellKind::Number => match (&self.formatter, v.parse::<f64>()) {
                (Some(format), Ok(n)) => format(n),
                _ => grouped(v),
            },
            CellKind::Date => crate::SimpleDate::parse_iso(v).map_or_else(
                || v.to_owned(),
                |date| {
                    format!(
                        "{} {} {}",
                        date.day,
                        MONTHS[date.month as usize - 1],
                        date.year
                    )
                },
            ),
            _ => v.into(),
        }
    }
    /// Freeze the first n visible columns.
    pub fn frozen(mut self, n: usize) -> Self {
        self.pin = n.min(self.order.len());
        self
    }
    /// Initially group by a zero-based column.
    pub fn grouped_by(mut self, k: usize) -> Self {
        if k < self.headers.len() {
            self.group = Some(k);
            self.rebuild()
        }
        self
    }
    /// Show a static loading state.
    pub fn set_loading(&mut self, on: bool) {
        self.hits.loading = on
    }
    /// Source records after edits.
    pub fn rows(&self) -> &[Vec<String>] {
        &self.rows
    }
    /// Visible source columns, in display order.
    pub fn columns(&self) -> &[usize] {
        &self.order
    }
    /// Number of data rows after filtering and folding.
    pub fn visible_rows(&self) -> usize {
        self.visible.len()
    }
    /// Source row and column of the last committed edit, including undo.
    pub fn take_edit(&mut self) -> Option<(usize, usize)> {
        self.edit_at.take()
    }
    /// Source row and column last chosen with the pointer or keyboard.
    pub fn take_choice(&mut self) -> Option<(usize, usize)> {
        self.choice.take()
    }
    fn choose(&mut self) {
        let (r, k) = self.cursor;
        self.choice = self.visible.get(r).copied().zip(self.order.get(k).copied());
    }
    /// Drain the changed flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Count and sum of numeric values in the selection.
    pub fn statistics(&self) -> (usize, f64) {
        self.stats
    }
    /// Selected cells as tab-separated rows.
    pub fn tsv(&self) -> String {
        self.range()
            .map(|r| {
                self.col_range()
                    .map(|k| self.value(r, k).replace(['\t', '\r', '\n'], " "))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn range(&self) -> std::ops::Range<usize> {
        self.anchor.0.min(self.cursor.0)
            ..(self.anchor.0.max(self.cursor.0) + 1).min(self.visible.len())
    }
    fn col_range(&self) -> std::ops::Range<usize> {
        self.anchor.1.min(self.cursor.1)
            ..(self.anchor.1.max(self.cursor.1) + 1).min(self.order.len())
    }
    fn raw(&self, r: usize, k: usize) -> &str {
        self.rows[r].get(k).map_or("", String::as_str)
    }
    fn value(&self, r: usize, k: usize) -> &str {
        self.raw(self.visible[r], self.order[k])
    }
    fn select(&mut self, p: Pos, extend: bool) {
        self.cursor = (
            p.0.min(self.visible.len().saturating_sub(1)),
            p.1.min(self.order.len().saturating_sub(1)),
        );
        if !extend {
            self.anchor = self.cursor
        }
        self.stats = (0, 0.);
        for r in self.range() {
            for k in self.col_range() {
                if self.kinds[self.order[k]] == CellKind::Number {
                    if let Ok(n) = self.value(r, k).parse::<f64>() {
                        self.stats.0 += 1;
                        self.stats.1 += n
                    }
                }
            }
        }
    }
    fn rebuild(&mut self) {
        let mut ids: Vec<_> = (0..self.rows.len())
            .filter(|&r| {
                self.filter
                    .as_ref()
                    .is_none_or(|(k, q)| self.raw(r, *k).to_lowercase().contains(q))
            })
            .collect();
        if let Some((k, reverse)) = self.sort {
            ids.sort_by(|&a, &b| {
                let (a, b) = (self.raw(a, k), self.raw(b, k));
                let cmp = if matches!(self.kinds[k], CellKind::Number | CellKind::Progress) {
                    a.parse::<f64>()
                        .unwrap_or_default()
                        .total_cmp(&b.parse().unwrap_or_default())
                } else {
                    a.cmp(b)
                };
                if reverse { cmp.reverse() } else { cmp }
            });
        }
        self.visible.clear();
        self.lines.clear();
        if let Some(k) = self.group {
            ids.sort_by(|&a, &b| self.raw(a, k).cmp(self.raw(b, k)));
            for set in ids
                .chunk_by(|&a, &b| self.raw(a, k) == self.raw(b, k))
                .map(|s| s.to_vec())
                .collect::<Vec<_>>()
            {
                let name = self.raw(set[0], k).to_owned();
                let mut sums = vec![0.; self.headers.len()];
                for &i in &set {
                    for (j, v) in sums.iter_mut().enumerate() {
                        if self.kinds[j] == CellKind::Number {
                            *v += self.raw(i, j).parse::<f64>().unwrap_or_default()
                        }
                    }
                }
                let closed = self.fold.contains(&name);
                self.lines.push(Line::Group(name, set.len(), sums));
                if !closed {
                    for i in set {
                        self.lines.push(Line::Row(self.visible.len()));
                        self.visible.push(i)
                    }
                }
            }
        } else {
            self.visible = ids;
            self.lines.extend((0..self.visible.len()).map(Line::Row))
        }
        self.select((0, 0), false);
        self.layout.offset = P::new(0., 0.);
        self.detail = false;
        self.phone_page = 0;
    }
}
