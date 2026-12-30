use super::*;
use std::collections::{BTreeSet, HashMap};
mod input;
mod view;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Chip(usize),
    Lane(usize),
    Header(usize),
    Row(usize),
    Cell(Pos),
    More,
    Back,
    Left,
    Right,
    Above,
    Below,
    Fields,
    Cycle(usize),
}
const LANES: [&str; 4] = ["Rows", "Columns", "Values", "Available"];
#[derive(Default)]
struct Group {
    label: String,
    parent: usize,
    depth: usize,
    children: Vec<usize>,
    fold: bool,
}
#[derive(Default)]
struct Bucket {
    sum: f64,
    n: usize,
}
impl Bucket {
    fn get(&self, stat: usize) -> f64 {
        match stat {
            1 => self.sum / self.n.max(1) as f64,
            2 => self.n as f64,
            _ => self.sum,
        }
    }
}
/// Interactive pivot with draggable field assignments and source-record drill-through.
pub struct PivotTable {
    hits: Hits<Action>,
    names: Vec<String>,
    data: Rows,
    axes: [Vec<usize>; 4],
    groups: Vec<Group>,
    shown: Vec<usize>,
    columns: Vec<String>,
    cells: HashMap<Pos, Bucket>,
    index: Vec<(usize, usize, usize)>,
    scale: Vec<f64>,
    stat: usize,
    sort: Option<(usize, bool)>,
    drill: Vec<usize>,
    filter: String,
    focus: Action,
    chip: Option<usize>,
    bars: bool,
    totals: bool,
    formatter: Option<NumberFormatter>,
    first: Pos,
    room: Pos,
    body: R,
    shelf: R,
    title: R,
    editor: R,
    field_offset: [usize; 4],
    fields: bool,
}
desk!(PivotTable);
impl PivotTable {
    /// Start with one dimension on each axis and one measure.
    pub fn new<X: Into<String>, Y: Into<String>>(
        items: impl IntoIterator<Item = (X, Y, f64)>,
    ) -> Self {
        Self::from_records(
            ["Group", "Category", "Amount"],
            items
                .into_iter()
                .map(|(x, y, n)| [x.into(), y.into(), n.to_string()]),
        )
    }
    /// First field goes to rows, second to columns and last to values. Remaining fields start in Available.
    pub fn from_records(
        names: impl IntoIterator<Item = impl Into<String>>,
        records_in: impl IntoIterator<Item = impl IntoIterator<Item = impl Into<String>>>,
    ) -> Self {
        let names = strings(names);
        let n = names.len();
        let mut axes: [Vec<usize>; 4] = Default::default();
        for i in 0..n {
            let lane = if i == n - 1 {
                2
            } else if i < 2 {
                i
            } else {
                3
            };
            axes[lane].push(i)
        }
        let mut v = Self {
            hits: Hits::new(),
            names,
            data: records(records_in),
            axes,
            groups: vec![],
            shown: vec![],
            columns: vec![],
            cells: HashMap::new(),
            index: vec![],
            scale: vec![],
            stat: 0,
            sort: None,
            drill: vec![],
            filter: String::new(),
            focus: Action::More,
            chip: None,
            bars: true,
            totals: true,
            formatter: None,
            first: (0, 0),
            room: (1, 1),
            body: R::ZERO,
            shelf: R::ZERO,
            title: R::ZERO,
            editor: R::ZERO,
            field_offset: [0; 4],
            fields: true,
        };
        v.rebuild();
        v
    }
    /// Include a final total for each measure across all column categories (on by default).
    pub fn with_row_totals(mut self, show: bool) -> Self {
        if self.totals != show {
            self.totals = show;
            self.rebuild()
        }
        self
    }
    /// Choose how to display aggregated values, including totals.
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
    fn is_total(&self, k: usize) -> bool {
        self.totals && !self.axes[1].is_empty() && k / self.measures() + 1 == self.columns.len()
    }
    /// Move a field by index to Rows, Columns, Values or Available (0 through 3).
    pub fn assign(&mut self, field: usize, lane: usize) {
        if field >= self.names.len() || lane >= 4 {
            return;
        }
        for axis in &mut self.axes {
            axis.retain(|&j| j != field)
        }
        self.axes[lane].push(field);
        self.chip = None;
        self.field_offset = [0; 4];
        self.focus = Action::Chip(field);
        self.rebuild()
    }
    /// Display a loading placeholder.
    pub fn set_loading(&mut self, v: bool) {
        self.hits.loading = v
    }
    /// Ordered field indices in Rows, Columns, Values and Available.
    pub fn axes(&self) -> &[Vec<usize>; 4] {
        &self.axes
    }
    /// Current aggregation (sum, average or count), row totals and comparison bars.
    pub fn settings(&self) -> (usize, bool, bool) {
        (self.stat, self.totals, self.bars)
    }
    /// Restore a complete arrangement in one pass. Every field must occur exactly once.
    pub fn configure(
        &mut self,
        axes: [Vec<usize>; 4],
        statistic: usize,
        totals: bool,
        bars: bool,
    ) -> bool {
        let mut fields = axes.iter().flatten().copied().collect::<Vec<_>>();
        fields.sort_unstable();
        if statistic > 2 || fields.into_iter().ne(0..self.names.len()) {
            return false;
        }
        self.axes = axes;
        self.stat = statistic;
        self.totals = totals;
        self.bars = bars;
        self.chip = None;
        self.field_offset = [0; 4];
        self.focus = Action::More;
        self.rebuild();
        true
    }
    /// Field indices used for grouping in order from outermost to innermost.
    pub fn row_fields(&self) -> &[usize] {
        &self.axes[0]
    }
    /// Input row indices contributing to the current drill-through.
    pub fn drill_indices(&self) -> &[usize] {
        &self.drill
    }
    /// Number of visible groups including the grand total.
    pub fn visible_count(&self) -> usize {
        self.shown.len()
    }
    /// Topmost group in the current sort order.
    pub fn first_label(&self) -> Option<&str> {
        self.shown.first().map(|&i| self.groups[i].label.as_str())
    }
    /// Statistic of the first measure at the requested outer row and column.
    pub fn aggregate(&self, row: &str, column: &str) -> Option<f64> {
        let i = self.groups[0]
            .children
            .iter()
            .find(|&&i| self.groups[i].label == row)?;
        let k = self.columns.iter().position(|v| v == column)?;
        self.read((*i, k * self.measures()))
    }
    fn measures(&self) -> usize {
        self.axes[2].len().max(1)
    }
    fn read(&self, p: Pos) -> Option<f64> {
        self.cells.get(&p).map(|v| v.get(self.stat))
    }
    fn rebuild(&mut self) {
        self.groups = vec![Group {
            label: "Grand total".into(),
            ..Group::default()
        }];
        self.first = (0, 0);
        self.sort = None;
        self.drill.clear();
        self.index.clear();
        self.cells.clear();
        let mut lookup = HashMap::new();
        let mut labels = BTreeSet::new();
        let mut found = vec![];
        for (i, row) in self.data.iter().enumerate() {
            if !self.filter.is_empty()
                && !row.iter().any(|s| s.to_lowercase().contains(&self.filter))
            {
                continue;
            }
            let value = |k: usize| row.get(k).map_or("", String::as_str);
            let mut parent = 0;
            for (depth, &k) in self.axes[0].iter().enumerate() {
                let name = value(k);
                let id = *lookup.entry((parent, name)).or_insert_with(|| {
                    let id = self.groups.len();
                    self.groups[parent].children.push(id);
                    self.groups.push(Group {
                        label: if name.is_empty() {
                            "(blank)".into()
                        } else {
                            name.into()
                        },
                        parent,
                        depth,
                        ..Group::default()
                    });
                    id
                });
                parent = id;
            }
            let key = self.axes[1].iter().map(|&k| value(k)).collect::<Vec<_>>();
            labels.insert(key.clone());
            found.push((i, parent, key))
        }
        let labels: Vec<_> = labels.into_iter().collect();
        self.columns = labels
            .iter()
            .map(|s| {
                if s.is_empty() {
                    "Total".into()
                } else {
                    s.join(" / ")
                }
            })
            .collect();
        let total = self.totals && !self.axes[1].is_empty() && !labels.is_empty();
        if total {
            self.columns.push("Total".into())
        }
        let count = self.measures();
        for (i, leaf, key) in found {
            let col = labels.partition_point(|v| v < &key);
            self.index.push((i, leaf, col));
            for (j, &k) in self.axes[2].iter().enumerate() {
                let val = self.data[i]
                    .get(k)
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|v| v.is_finite());
                if val.is_none() && self.stat != 2 {
                    continue;
                }
                let mut node = leaf;
                loop {
                    let cell = self.cells.entry((node, col * count + j)).or_default();
                    cell.sum += val.unwrap_or_default();
                    cell.n += 1;
                    if total {
                        // Accumulate records, not subgroup means, to weight averages correctly.
                        let cell = self
                            .cells
                            .entry((node, labels.len() * count + j))
                            .or_default();
                        cell.sum += val.unwrap_or_default();
                        cell.n += 1;
                    }
                    if node == 0 {
                        break;
                    }
                    node = self.groups[node].parent
                }
            }
        }
        self.scale = vec![0.; count];
        // Grand totals aren't comparable to individual categories and would flatten the bars.
        for (&(i, k), v) in &self.cells {
            if i == 0 || self.is_total(k) {
                continue;
            }
            self.scale[k % count] = self.scale[k % count].max(v.get(self.stat).abs())
        }
        self.arrange()
    }
    fn arrange(&mut self) {
        self.shown.clear();
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            if i > 0 {
                self.shown.push(i)
            }
            if self.groups[i].fold {
                continue;
            }
            let mut children = std::mem::take(&mut self.groups[i].children);
            children.sort_by(|&x, &y| {
                if let Some((k, desc)) = self.sort {
                    let a = self.read((x, k));
                    let b = self.read((y, k));
                    return match (a, b) {
                        (Some(a), Some(b)) => {
                            if desc {
                                b.total_cmp(&a)
                            } else {
                                a.total_cmp(&b)
                            }
                        }
                        _ => b.is_some().cmp(&a.is_some()),
                    };
                }
                self.groups[x].label.cmp(&self.groups[y].label)
            });
            stack.extend(children.iter().rev().copied());
            self.groups[i].children = children
        }
        if !self.index.is_empty() {
            self.shown.push(0)
        }
    }
    fn open(&mut self, (i, k): Pos) {
        if self.read((i, k)).is_none() {
            return;
        }
        let count = self.measures();
        self.drill.clear();
        for &(id, mut leaf, col) in &self.index {
            if col != k / count && !self.is_total(k) {
                continue;
            }
            while leaf != 0 && leaf != i {
                leaf = self.groups[leaf].parent
            }
            if leaf == i
                && (self.stat == 2
                    || self.data[id]
                        .get(self.axes[2][k % count])
                        .and_then(|s| s.parse::<f64>().ok())
                        .is_some_and(f64::is_finite))
            {
                self.drill.push(id)
            }
        }
        self.first = (0, 0);
        self.focus = Action::Back
    }
    fn heading(&self, k: usize) -> String {
        if !self.drill.is_empty() {
            return self.names[k].clone();
        }
        let m = self.measures();
        let label = &self.columns[k / m];
        if m == 1 {
            label.clone()
        } else {
            format!("{} · {}", label, self.names[self.axes[2][k % m]])
        }
    }
}
