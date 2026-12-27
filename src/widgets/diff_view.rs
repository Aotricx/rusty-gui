//! Unified and side-by-side diff viewer with intra-line highlights, folding,
//! line numbers, selection, copy and hunk navigation. Rows are virtualised.

use super::{
    card::{focus, ink},
    code_surface::{
        LONG_ROW, Metrics, MixedRow, ScrollPane, metrics, mono, paint_runs, visible, visible_cells,
    },
    copy_size,
};
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight, Key,
    LayoutNode, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    clipboard::{Clipboard, SystemClipboard},
    code::{byte_at_col, byte_at_col_from, cols_after, line_cols, row_starts},
    diff::{
        DiffLayout, DiffModel, DiffPosition, DisplayMap, LineRef, MOST_MARKS, Mark, Row,
        marks_from, row_for, surviving,
    },
    font,
    input::{CursorIcon, StillPress},
    layout_engine::ScrollAxes,
    syntax::{Highlighter, Kind, Lang, LineSource, Token},
    text::word_range_at,
    untrusted::display_text,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};

/// Below this many widest spacing steps the side-by-side layout falls back to
/// unified.
const SPLIT_MIN_STEPS: f32 = 20.;
const TAB: usize = 4;
/// Most files whose place is remembered.
const MOST_PLACES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    Unified,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
struct Sel {
    pane: Pane,
    anchor: (usize, usize),
    head: (usize, usize),
}

/// Rows of each display row, and where a line continues in the next ones.
type Wrapped = (Vec<u32>, HashMap<(usize, bool), Vec<(usize, usize)>>);

struct Side<'a>(&'a DiffModel, bool);
impl LineSource for Side<'_> {
    fn line_count(&self) -> usize {
        if self.1 {
            self.0.new_len()
        } else {
            self.0.old_len()
        }
        .max(1)
    }
    fn line(&self, i: usize) -> &str {
        if self.1 {
            self.0.new_line(i)
        } else {
            self.0.old_line(i)
        }
    }
}

#[derive(Clone, Copy)]
struct PaneGeom {
    x: f32,
    w: f32,
    gutter: f32,
    code_x: f32,
    code_w: f32,
}

/// Diff of two texts or a patch, rendered as unified or side-by-side rows.
///
/// Keyboard (when focused): Up/Down move the current row, Alt+Up/Down jump
/// between hunks, Enter expands a folded region, Page Up/Down/Home/End move
/// further, and the primary shortcut plus A or C selects all or copies.
pub struct DiffView {
    id: WidgetId,
    bounds: Rect,
    model: DiffModel,
    pref: DiffLayout,
    effective: DiffLayout,
    lang: Lang,
    context: Option<usize>,
    wrap: bool,
    expanded: HashSet<usize>,
    map: DisplayMap,
    map_key: Cell<(DiffLayout, Option<usize>, usize)>,
    hl_old: RefCell<Highlighter>,
    hl_new: RefCell<Highlighter>,
    pane: ScrollPane,
    m: Metrics,
    heights: Vec<u32>,
    prefix: Vec<usize>,
    /// Where each wrapped row of a line continues, by display row and whether
    /// it is the right pane. Filled with `heights`.
    breaks: HashMap<(usize, bool), Vec<(usize, usize)>>,
    /// Widest line in cells, found once per row plan.
    widest: Option<usize>,
    wrap_cols: usize,
    geom: [PaneGeom; 2],
    current: usize,
    hunk: Option<usize>,
    sel: Option<Sel>,
    dragging: bool,
    still: StillPress,
    auto: Option<f32>,
    last_pointer: Point,
    hovered_fold: Option<usize>,
    clipboard: Rc<RefCell<dyn Clipboard>>,
    painted: Cell<usize>,
    needs_wrap: bool,
    /// The layout, the cells of a row and the rows it took when last measured
    /// before a layout at that width.
    measured: Cell<Option<(DiffLayout, usize, usize)>>,
    /// The file shown, when the application said which.
    file: Option<String>,
    /// Where other files were left, oldest first.
    places: Vec<DiffPosition>,
    /// The place to return to once the rows are laid out.
    resume: Option<DiffPosition>,
}

impl DiffView {
    /// Creates a side-by-side view of `model`, showing every line.
    #[must_use]
    pub fn new(model: DiffModel) -> Self {
        let mut v = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            model,
            pref: DiffLayout::SideBySide,
            effective: DiffLayout::SideBySide,
            lang: Lang::Plain,
            context: None,
            wrap: true,
            expanded: HashSet::new(),
            map: empty_plan(),
            map_key: Cell::new((DiffLayout::SideBySide, None, 0)),
            hl_old: RefCell::new(Highlighter::new(Lang::Plain)),
            hl_new: RefCell::new(Highlighter::new(Lang::Plain)),
            pane: ScrollPane::new(),
            m: Metrics {
                size: 13.,
                cw: 8.,
                row: 20.,
                text_h: 16.,
            },
            heights: Vec::new(),
            prefix: Vec::new(),
            breaks: HashMap::new(),
            widest: None,
            wrap_cols: 0,
            geom: [PaneGeom {
                x: 0.,
                w: 0.,
                gutter: 0.,
                code_x: 0.,
                code_w: 0.,
            }; 2],
            current: 0,
            hunk: None,
            sel: None,
            dragging: false,
            still: StillPress::default(),
            auto: None,
            last_pointer: Point::ZERO,
            hovered_fold: None,
            clipboard: Rc::new(RefCell::new(SystemClipboard::new())),
            painted: Cell::new(0),
            needs_wrap: true,
            measured: Cell::new(None),
            file: None,
            places: Vec::new(),
            resume: None,
        };
        v.rebuild_map();
        v
    }

    /// Sets the language used to colour code.
    #[must_use]
    pub fn with_language(mut self, lang: Lang) -> Self {
        self.set_language(lang);
        self
    }

    /// Chooses unified or side-by-side. Side-by-side still falls back to
    /// unified in narrow views.
    #[must_use]
    pub fn with_layout(mut self, layout: DiffLayout) -> Self {
        self.set_layout(layout);
        self
    }

    /// Folds unchanged runs, keeping `lines` around each change.
    #[must_use]
    pub fn with_context(mut self, lines: Option<usize>) -> Self {
        self.set_context(lines);
        self
    }

    /// Uses an application-supplied clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Rc::new(RefCell::new(clipboard));
        self
    }

    /// Sets the language used to colour code.
    pub fn set_language(&mut self, lang: Lang) {
        self.lang = lang;
        self.hl_old.replace(Highlighter::new(lang));
        self.hl_new.replace(Highlighter::new(lang));
    }

    /// Replaces the diff shown, resetting folds, selection and scroll. To update a diff that is
    /// being read, use [`Self::show`].
    pub fn set_model(&mut self, model: DiffModel) {
        self.model = model;
        self.expanded.clear();
        self.sel = None;
        self.current = 0;
        self.hunk = None;
        self.hl_old.replace(Highlighter::new(self.lang));
        self.hl_new.replace(Highlighter::new(self.lang));
        self.pane.state.set_offset(0., 0.);
        self.file = None;
        self.resume = None;
        self.rebuild_map();
    }

    /// Shows `model` as the diff of `file`, for a diff that changes while it is read.
    ///
    /// When `file` is the one already shown, the line at the top of the view stays where it is,
    /// found again by its content even if its number changed. If that line is gone the next line
    /// on screen that survived holds its place, and if none did the view goes to the same line
    /// number. Folds the reader opened stay open. A view at the very start stays there.
    ///
    /// Another `file` opens where it was last left, or at the start. [`Self::set_model`] always
    /// starts over and forgets which file is shown.
    pub fn show(&mut self, file: impl Into<String>, model: DiffModel) {
        let file = file.into();
        let here = self.reading_position();
        let next = if self.file.as_ref() == Some(&file) {
            Some(here)
        } else {
            if here.file.is_some() {
                self.places.retain(|p| p.file != here.file);
                if self.places.len() >= MOST_PLACES {
                    self.places.remove(0);
                }
                self.places.push(here);
            }
            let known = |p: &DiffPosition| p.file() == Some(file.as_str());
            self.places.iter().find(|p| known(p)).cloned()
        };
        self.set_model(model);
        self.file = Some(file);
        self.resume = next;
    }

    /// The reader's place, to give to [`Self::restore_position`] later. Use it when the view
    /// itself is rebuilt; [`Self::show`] keeps the place in a view that is reused.
    #[must_use]
    pub fn reading_position(&self) -> DiffPosition {
        if let Some(waiting) = &self.resume {
            return waiting.clone();
        }
        let offset = self.pane.offset();
        let rows = self.visible_rows();
        let marks = |rows: Range<usize>| {
            rows.flat_map(|i| {
                let below = (self.row_top(i) - offset.y) / self.m.row;
                self.lines_of(i)
                    .into_iter()
                    .flatten()
                    .map(move |(new_side, line)| (new_side, line, below))
            })
            .map(|(new_side, line, below)| Mark::of(&self.model, new_side, line, below))
            .take(MOST_MARKS)
            .collect::<Vec<_>>()
        };
        let near = self.current..self.map.len().min(self.current.saturating_add(8));
        DiffPosition {
            file: self.file.clone(),
            at_start: offset.y <= 0.,
            scroll_x: offset.x,
            screen: marks(rows),
            current: if self.current == 0 {
                Vec::new()
            } else {
                marks(near)
            },
            opened: self
                .expanded
                .iter()
                .filter_map(|&key| self.model.fold_start(key))
                .map(|line| marks_from(&self.model, line))
                .collect(),
        }
    }

    /// Returns to a place taken by [`Self::reading_position`], following the same rules as
    /// [`Self::show`]. It takes effect at the next layout. Returns `false`, changing nothing,
    /// when the position belongs to another file.
    pub fn restore_position(&mut self, position: &DiffPosition) -> bool {
        if let (Some(a), Some(b)) = (&self.file, &position.file) {
            if a != b {
                return false;
            }
        }
        self.resume = Some(position.clone());
        true
    }

    /// The lines a row shows, the new one first: side, then index.
    fn lines_of(&self, row: usize) -> [Option<(bool, usize)>; 2] {
        match self.map.row(&self.model, row) {
            Some(Row::Context { new, .. } | Row::Added { new, .. }) => {
                [Some((true, new.index)), None]
            }
            Some(Row::Removed { old, .. }) => [Some((false, old.index)), None],
            Some(Row::Changed { old, new }) => {
                [new.map(|l| (true, l.index)), old.map(|l| (false, l.index))]
            }
            Some(Row::Fold { .. }) | None => [None, None],
        }
    }

    /// Opens the folds that hide what the reader had opened. Rows are planned again if any did.
    fn reopen(&mut self, position: &DiffPosition) {
        let keys: Vec<usize> = position
            .opened
            .iter()
            .filter_map(|marks| surviving(&self.model, marks))
            .filter_map(|(mark, line)| self.map.row_of(&self.model, mark.new_side, line))
            .filter_map(|row| self.map.fold_key(row))
            .collect();
        if !keys.is_empty() {
            self.expanded.extend(keys);
            self.rebuild_map();
        }
    }

    /// Scrolls to `position` in rows that are laid out.
    fn resume_at(&mut self, position: &DiffPosition) {
        if let Some((row, _)) = row_for(&self.model, &self.map, &position.current) {
            self.current = row;
            self.hunk = self.map.hunk_rows().iter().position(|&r| r == row);
        }
        let y = if position.at_start {
            0.
        } else {
            row_for(&self.model, &self.map, &position.screen).map_or(0., |(row, below)| {
                // A line that wraps into fewer rows now has no such part to return to.
                let rows = self.rows_of(row) as f32;
                let below = if below <= -rows { 1. - rows } else { below };
                self.row_top(row) - below * self.m.row
            })
        };
        self.pane.set_offset(position.scroll_x, y);
    }

    /// Chooses unified or side-by-side.
    pub fn set_layout(&mut self, layout: DiffLayout) {
        self.pref = layout;
        self.rebuild_map();
    }

    /// Folds unchanged runs (`Some(n)` keeps `n` lines of context) or shows all (`None`).
    pub fn set_context(&mut self, lines: Option<usize>) {
        self.context = lines;
        self.expanded.clear();
        self.rebuild_map();
    }

    /// Wraps long lines at the viewport edge instead of scrolling sideways.
    pub fn set_wrap(&mut self, wrap: bool) {
        self.wrap = wrap;
        self.needs_wrap = true;
        self.measured.set(None);
    }

    /// The layout actually used after the width fallback.
    #[must_use]
    pub fn effective_layout(&self) -> DiffLayout {
        self.effective
    }

    /// The diff shown.
    #[must_use]
    pub fn model(&self) -> &DiffModel {
        &self.model
    }

    /// Number of changed regions.
    #[must_use]
    pub fn hunk_count(&self) -> usize {
        self.map.hunk_rows().len()
    }

    /// Index of the hunk last navigated to.
    #[must_use]
    pub fn current_hunk(&self) -> Option<usize> {
        self.hunk
    }

    /// Scrolls to the next hunk. Returns its index.
    pub fn next_hunk(&mut self) -> Option<usize> {
        let n = self.hunk_count();
        if n == 0 {
            return None;
        }
        let next = match self.hunk {
            Some(h) => (h + 1).min(n - 1),
            None => self.map.hunk_at_or_after(self.current).unwrap_or(n - 1),
        };
        self.go_hunk(next);
        Some(next)
    }

    /// Scrolls to the previous hunk. Returns its index.
    pub fn prev_hunk(&mut self) -> Option<usize> {
        let n = self.hunk_count();
        if n == 0 {
            return None;
        }
        let prev = match self.hunk {
            Some(h) => h.saturating_sub(1),
            None => self
                .map
                .hunk_rows()
                .iter()
                .rposition(|&r| r < self.current)
                .unwrap_or(0),
        };
        self.go_hunk(prev);
        Some(prev)
    }

    fn go_hunk(&mut self, h: usize) {
        self.hunk = Some(h);
        self.current = self.map.hunk_rows()[h];
        let top = (self.row_top(self.current) - self.m.row * 3.).max(0.);
        let x = self.pane.offset().x;
        self.pane.set_offset(x, top);
    }

    /// Rows currently materialised (visible window).
    #[must_use]
    pub fn visible_rows(&self) -> Range<usize> {
        let vh = self.pane.viewport.height;
        let y = self.pane.offset().y;
        let first = self.row_at(y);
        let last = (self.row_at(y + vh) + 1).min(self.map.len());
        first.min(last)..last
    }

    /// Rows painted by the last paint, for virtualisation checks.
    #[must_use]
    pub fn painted_rows(&self) -> usize {
        self.painted.get()
    }

    /// Current scroll offset.
    #[must_use]
    pub fn scroll_offset(&self) -> Point {
        self.pane.offset()
    }

    /// Total display rows.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.map.len()
    }

    /// Expands the folded region identified by a fold row's key.
    pub fn expand(&mut self, key: usize) {
        self.expanded.insert(key);
        self.sel = None;
        self.rebuild_map();
    }

    fn rebuild_map(&mut self) {
        self.map = self
            .model
            .display(self.effective, self.context, &self.expanded);
        self.map_key
            .set((self.effective, self.context, self.expanded.len()));
        self.needs_wrap = true;
        self.measured.set(None);
        self.sel = None;
        // Row numbers now name other lines.
        self.heights.clear();
        self.prefix.clear();
        self.breaks.clear();
        self.widest = None;
    }

    // ---- geometry ----------------------------------------------------------

    fn digits(&self) -> usize {
        self.model.max_line_number().max(1).to_string().len().max(3)
    }

    fn row_top(&self, i: usize) -> f32 {
        if self.heights.is_empty() {
            i as f32 * self.m.row
        } else {
            self.prefix
                .get(i)
                .copied()
                .unwrap_or_else(|| self.prefix.last().copied().unwrap_or(0)) as f32
                * self.m.row
        }
    }

    fn content_height(&self) -> f32 {
        if self.heights.is_empty() {
            self.map.len() as f32 * self.m.row
        } else {
            self.prefix.last().copied().unwrap_or(0) as f32 * self.m.row
        }
    }

    fn row_at(&self, y: f32) -> usize {
        let r = (y.max(0.) / self.m.row) as usize;
        if self.heights.is_empty() {
            r.min(self.map.len().saturating_sub(1))
        } else {
            (self.prefix.partition_point(|&p| p <= r).max(1) - 1)
                .min(self.map.len().saturating_sub(1))
        }
    }

    fn rows_of(&self, i: usize) -> usize {
        self.heights.get(i).map_or(1, |&h| h as usize)
    }

    fn text_for(&self, row: &Row, pane: Pane) -> Option<&str> {
        let (o, n) = (|i| self.model.old_line(i), |i| self.model.new_line(i));
        match (row, pane) {
            (Row::Context { old, .. }, Pane::Left) => Some(o(old.index)),
            (Row::Context { new, .. }, _) => Some(n(new.index)),
            (Row::Removed { old, .. }, _) => Some(o(old.index)),
            (Row::Added { new, .. }, _) => Some(n(new.index)),
            (Row::Changed { old, .. }, Pane::Left) => old.map(|l| o(l.index)),
            (Row::Changed { new, .. }, _) => new.map(|l| n(l.index)),
            (Row::Fold { .. }, _) => None,
        }
    }

    fn panes(&self) -> &'static [Pane] {
        panes_of(self.effective)
    }

    fn pane_geom(&self, p: Pane) -> PaneGeom {
        self.geom[usize::from(p == Pane::Right)]
    }

    /// The layout that fits in a view of this width.
    fn layout_for(&self, width: f32, ctx: &UiContext<'_>) -> DiffLayout {
        if self.pref == DiffLayout::SideBySide
            && width >= ctx.theme.spacing.s8 * SPLIT_MIN_STEPS
            && !ctx.compact
        {
            DiffLayout::SideBySide
        } else {
            DiffLayout::Unified
        }
    }

    /// Where the panes of `layout` stand in the view `v`.
    fn geometry(
        &self,
        v: Rect,
        layout: DiffLayout,
        m: Metrics,
        ctx: &UiContext<'_>,
    ) -> [PaneGeom; 2] {
        let mut geom = self.geom;
        let pad = ctx.theme.spacing.s2;
        let num = self.digits() as f32 * m.cw + pad * 2.;
        let marker = m.cw + pad;
        // Code does not touch the edge of the numbers.
        let air = ctx.theme.spacing.s1;
        if layout == DiffLayout::SideBySide {
            let half = ((v.width - 1.) * 0.5).floor();
            for (i, x) in [v.x, v.x + half + 1.].into_iter().enumerate() {
                let w = if i == 0 { half } else { v.width - half - 1. };
                geom[i] = PaneGeom {
                    x,
                    w,
                    gutter: num + marker,
                    code_x: x + num + marker + air,
                    code_w: w - num - marker - air,
                };
            }
        } else {
            let g = num * 2. + marker;
            geom[0] = PaneGeom {
                x: v.x,
                w: v.width,
                gutter: g,
                code_x: v.x + g + air,
                code_w: v.width - g - air,
            };
        }
        geom
    }

    /// How many rows every line of `map` takes with `cols` cells in a row, and
    /// where they continue.
    fn wrapped(&self, map: &DisplayMap, layout: DiffLayout, cols: usize) -> Wrapped {
        let n = map.len();
        let mut heights = Vec::with_capacity(n);
        let mut breaks = HashMap::new();
        for i in 0..n {
            let mut h = 1;
            if let Some(r) = map.row(&self.model, i) {
                for &p in panes_of(layout) {
                    let Some(t) = self.text_for(&r, p) else {
                        continue;
                    };
                    if t.len() <= cols && t.is_ascii() && !t.contains('\t') {
                        continue;
                    }
                    let starts = row_starts(t, cols, TAB);
                    if !starts.is_empty() {
                        h = h.max(starts.len() + 1);
                        breaks.insert((i, p == Pane::Right), starts);
                    }
                }
            }
            heights.push(h as u32);
        }
        (heights, breaks)
    }

    fn rebuild_wrap(&mut self, cols: usize) {
        self.needs_wrap = false;
        self.wrap_cols = cols;
        self.heights.clear();
        self.prefix.clear();
        self.breaks.clear();
        if !self.wrap {
            return;
        }
        let (heights, breaks) = self.wrapped(&self.map, self.effective, cols);
        self.breaks = breaks;
        if heights.iter().all(|h| *h == 1) {
            return;
        }
        let mut sum = 0;
        self.prefix.push(0);
        self.prefix.extend(heights.iter().map(|h| {
            sum += *h as usize;
            sum
        }));
        self.heights = heights;
    }

    /// How tall all lines are in a view of this width, laid out there or not.
    fn height_at(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let m = metrics(ctx);
        let layout = self.layout_for(width, ctx);
        let view = Rect::new(0., 0., width, 0.);
        let cols = columns(&self.geometry(view, layout, m, ctx), layout, m);
        if !self.needs_wrap && layout == self.map_key.get().0 && cols == self.wrap_cols {
            let rows = self.prefix.last().copied().unwrap_or(self.map.len());
            return rows as f32 * m.row;
        }
        if let Some((_, _, rows)) = self.measured.get().filter(|k| (k.0, k.1) == (layout, cols)) {
            return rows as f32 * m.row;
        }
        let other;
        let map = if layout == self.map_key.get().0 {
            &self.map
        } else {
            other = self.model.display(layout, self.context, &self.expanded);
            &other
        };
        let rows = if self.wrap {
            let (heights, _) = self.wrapped(map, layout, cols);
            heights.iter().map(|h| *h as usize).sum()
        } else {
            map.len()
        };
        self.measured.set(Some((layout, cols, rows)));
        rows as f32 * m.row
    }

    fn max_cols(&self) -> usize {
        // Widest line across the diff, found lazily over at most the first 5,000 rows
        // plus the changed rows; enough to size the horizontal scroll range.
        let mut max = 0;
        let n = self.map.len().min(5_000);
        for i in 0..n {
            if let Some(r) = self.map.row(&self.model, i) {
                for &p in self.panes() {
                    if let Some(t) = self.text_for(&r, p) {
                        max = max.max(line_cols(t, TAB));
                    }
                }
            }
        }
        max
    }

    /// Bytes of `text` on sub-row `sub` of display row `i`, and the cell it
    /// starts at.
    fn sub_row(&self, i: usize, pane: Pane, sub: usize, text: &str) -> (usize, usize, usize) {
        let breaks = self
            .breaks
            .get(&(i, pane == Pane::Right))
            .map_or(&[][..], Vec::as_slice);
        let edge = |n: usize| breaks.get(n).copied();
        let (start, col) = if sub == 0 {
            (0, 0)
        } else {
            edge(sub - 1).unwrap_or((text.len(), 0))
        };
        let end = edge(sub).map_or(text.len(), |(byte, _)| byte);
        (start, end.max(start), col)
    }

    /// What assistive technology reads for a row.
    fn row_name(&self, row: &Row) -> String {
        const MOST: usize = 512;
        let line = |what: &str, number: usize, text: &str| {
            let end = text.char_indices().nth(MOST).map_or(text.len(), |(i, _)| i);
            format!("{what} {number}: {}", display_text(&text[..end]))
        };
        let removed = |l: LineRef| line("Removed line", l.number, self.model.old_line(l.index));
        let added = |l: LineRef| line("Added line", l.number, self.model.new_line(l.index));
        match row {
            Row::Fold { hidden, header, .. } => header.as_deref().map_or_else(
                || format!("{hidden} unchanged lines"),
                |h| display_text(h).into_owned(),
            ),
            Row::Context { new, .. } => line("Line", new.number, self.model.new_line(new.index)),
            Row::Removed { old, .. } => removed(*old),
            Row::Added { new, .. } => added(*new),
            Row::Changed { old, new } => [old.map(removed), new.map(added)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("; "),
        }
    }

    /// Nodes for the rows in view, so assistive technology can read them.
    fn row_nodes(&self) -> Vec<LayoutNode> {
        let v = self.pane.viewport;
        let oy = self.pane.offset().y;
        self.visible_rows()
            .filter_map(|i| {
                let name = self.row_name(&self.map.row(&self.model, i)?);
                let top = v.y + self.row_top(i) - oy;
                let height = self.rows_of(i) as f32 * self.m.row;
                let bounds = Rect::new(v.x, top, v.width, height);
                let semantics = Semantics::new(AccessRole::ListItem)
                    .named(name.clone())
                    .selected(i == self.current);
                let id = self.id.derived(i as u32);
                Some(LayoutNode::new(id, name, WidgetRole::Text, bounds).with_semantics(semantics))
            })
            .collect()
    }

    // ---- selection -----------------------------------------------------------

    /// Tells a touch surface where the ends of the selection are.
    fn mark(&self) {
        use crate::input::marks::{Marks, report, wanted};
        let Some(s) = self.sel.filter(|_| wanted()) else {
            return;
        };
        let (v, g) = (self.pane.viewport, self.pane_geom(s.pane));
        let shift = if self.wrap { 0. } else { self.pane.offset().x };
        let at = |(i, byte): (usize, usize)| {
            let row = self.map.row(&self.model, i)?;
            let text = self.text_for(&row, s.pane)?;
            let rows = (0..self.rows_of(i)).map(|sub| (sub, self.sub_row(i, s.pane, sub, text)));
            let (sub, (start, _, _)) = rows.filter(|(_, r)| r.0 <= byte).last()?;
            let base = text.get(..start)?;
            let col = cols_after(text.get(start..byte)?, cols_after(base, 0, TAB), TAB)
                - cols_after(base, 0, TAB);
            let y = v.y + self.row_top(i) - self.pane.offset().y + sub as f32 * self.m.row;
            let x = g.code_x - shift + col as f32 * self.m.cw;
            Some(Rect::new(x, y, 0., self.m.row))
        };
        if let (Some(anchor), Some(head)) = (at(s.anchor), at(s.head)) {
            report(Marks {
                anchor,
                head,
                clip: Rect::new(g.code_x, v.y, g.code_w, v.height),
                editable: false,
            });
        }
    }
    fn hit(&self, pos: Point, pane_hint: Option<Pane>) -> Option<(Pane, usize, usize)> {
        let v = self.pane.viewport;
        if self.map.is_empty() {
            return None;
        }
        let pane = pane_hint.unwrap_or_else(|| {
            if self.effective == DiffLayout::SideBySide {
                if pos.x < self.geom[1].x {
                    Pane::Left
                } else {
                    Pane::Right
                }
            } else {
                Pane::Unified
            }
        });
        let g = self.pane_geom(pane);
        let y = pos.y - v.y + self.pane.offset().y;
        let i = self.row_at(y);
        let row = self.map.row(&self.model, i)?;
        let text = self.text_for(&row, pane)?;
        let sub = if self.heights.is_empty() {
            0
        } else {
            (((y - self.row_top(i)) / self.m.row).max(0.) as usize).min(self.rows_of(i) - 1)
        };
        let x = pos.x - g.code_x + if self.wrap { 0. } else { self.pane.offset().x };
        let col = x / self.m.cw;
        let byte = if let Some(mixed) = self.mixed_row(i, pane, sub, text) {
            mixed.hit(x).0
        } else if self.wrap && self.rows_of(i) > 1 {
            let (start, end, base) = self.sub_row(i, pane, sub, text);
            start + byte_at_col_from(&text[start..end], base, base as f32 + col, TAB)
        } else {
            byte_at_col(text, col, TAB)
        };
        Some((pane, i, byte))
    }

    fn mixed_row(&self, i: usize, pane: Pane, sub: usize, text: &str) -> Option<MixedRow> {
        let (start, end, base) = if self.wrap && self.rows_of(i) > 1 {
            self.sub_row(i, pane, sub, text)
        } else {
            (0, text.len(), 0)
        };
        if end - start > LONG_ROW {
            return None;
        }
        let tokens = || {
            let row = self.map.row(&self.model, i);
            let source = row.and_then(|row| source_of(&row, pane));
            match source {
                Some((index, new)) if self.lang != Lang::Markdown => self.line_tokens(new, index),
                _ => Vec::new(),
            }
        };
        MixedRow::new(text, start..end, base, TAB, self.m.size, tokens)
    }

    /// The text currently selected, if any.
    #[must_use]
    pub fn selected_text(&self) -> Option<String> {
        let s = self.sel?;
        let (a, b) = if s.anchor <= s.head {
            (s.anchor, s.head)
        } else {
            (s.head, s.anchor)
        };
        if a == b {
            return None;
        }
        let mut out = String::new();
        for i in a.0..=b.0.min(self.map.len().saturating_sub(1)) {
            let Some(row) = self.map.row(&self.model, i) else {
                continue;
            };
            let Some(t) = self.text_for(&row, s.pane) else {
                continue;
            };
            let from = if i == a.0 { a.1.min(t.len()) } else { 0 };
            let to = if i == b.0 { b.1.min(t.len()) } else { t.len() };
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&t[from..to.max(from)]);
        }
        Some(out)
    }

    /// Copies the selection to the clipboard. Returns `false` with nothing selected.
    pub fn copy_selection(&mut self) -> bool {
        match self.selected_text() {
            Some(t) => self.clipboard.borrow_mut().write_text(&t).is_ok(),
            None => false,
        }
    }

    fn select_all(&mut self) {
        let pane = if self.effective == DiffLayout::SideBySide {
            Pane::Right
        } else {
            Pane::Unified
        };
        let last = self.map.len().saturating_sub(1);
        let end = self
            .map
            .row(&self.model, last)
            .and_then(|r| self.text_for(&r, pane).map(str::len))
            .unwrap_or(0);
        self.sel = Some(Sel {
            pane,
            anchor: (0, 0),
            head: (last, end),
        });
    }

    fn ensure_visible(&mut self, i: usize) {
        let top = self.row_top(i);
        let bottom = top + self.rows_of(i) as f32 * self.m.row;
        self.pane.reveal_lines(self.pane.offset().x, top, bottom);
    }

    fn move_current(&mut self, to: usize) {
        self.current = to.min(self.map.len().saturating_sub(1));
        self.hunk = self.map.hunk_rows().iter().position(|&r| r == self.current);
        self.ensure_visible(self.current);
    }

    fn fold_key_at(&self, row: usize) -> Option<usize> {
        match self.map.row(&self.model, row)? {
            Row::Fold {
                key,
                expandable: true,
                ..
            } => Some(key),
            _ => None,
        }
    }

    // ---- painting --------------------------------------------------------------

    fn colors(&self, ctx: &UiContext<'_>) -> Colors {
        let p = &ctx.theme.palette;
        let base = p.surface_sunken;
        Colors {
            base,
            gutter: p.surface,
            add: base.mix(p.success, 0.16),
            add_gutter: p.surface.mix(p.success, 0.30),
            add_text: base.mix(p.success, 0.34),
            del: base.mix(p.danger, 0.16),
            del_gutter: p.surface.mix(p.danger, 0.30),
            del_text: base.mix(p.danger, 0.34),
            empty: p.surface,
            fold: p.surface_raised,
        }
    }

    fn line_tokens(&self, new_side: bool, index: usize) -> Vec<Token> {
        let source = Side(&self.model, new_side);
        let hl = if new_side { &self.hl_new } else { &self.hl_old };
        hl.borrow_mut().tokens(&source, index)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_text_pane(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        i: usize,
        top: f32,
        pane: Pane,
        row: &Row,
        col: &Colors,
        cache: &mut Vec<(Kind, Color)>,
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let g = self.pane_geom(pane);
        let (num_old, num_new, kind) = match (row, pane) {
            (Row::Context { old, new }, Pane::Unified) => (Some(old.number), Some(new.number), 0),
            (Row::Context { old, .. }, Pane::Left) => (Some(old.number), None, 0),
            (Row::Context { new, .. }, _) => (None, Some(new.number), 0),
            (Row::Removed { old, .. }, _) => (Some(old.number), None, -1),
            (Row::Added { new, .. }, _) => (None, Some(new.number), 1),
            (Row::Changed { old, .. }, Pane::Left) => (
                old.map(|l| l.number),
                None,
                if old.is_some() { -1 } else { 2 },
            ),
            (Row::Changed { new, .. }, _) => (
                None,
                new.map(|l| l.number),
                if new.is_some() { 1 } else { 2 },
            ),
            (Row::Fold { .. }, _) => return,
        };
        let (bg, gutter_bg) = match kind {
            -1 => (col.del, col.del_gutter),
            1 => (col.add, col.add_gutter),
            2 => (col.empty, col.empty),
            _ => (col.base, col.gutter),
        };
        let height = self.rows_of(i) as f32 * self.m.row;
        let area = Rect::new(g.x, top, g.w, height);
        c.fill_rect(area, bg);
        c.fill_rect(Rect::new(g.x, top, g.gutter, height), gutter_bg);
        // Gutter: numbers and the +/- marker, so state never relies on colour alone.
        let pad = t.spacing.s2;
        let num_w = self.digits() as f32 * self.m.cw;
        let small = t.type_scale.label;
        let ink_g = ink(p.muted, gutter_bg, t);
        let mut nx = g.x + pad;
        // The smaller numbers stand on the line of the code.
        let number_y = (self.m.row - self.m.text_h) * 0.5 + (self.m.size - small).max(0.);
        mono(|| {
            let slots: &[Option<usize>] = if pane == Pane::Unified {
                &[num_old, num_new]
            } else if pane == Pane::Left {
                &[num_old]
            } else {
                &[num_new]
            };
            for n in slots {
                if let Some(n) = n {
                    let s = n.to_string();
                    let w = font::measure_text(&s, small, FontWeight::Regular).width;
                    c.draw_text(
                        &s,
                        Point::new(nx + num_w - w, top + number_y),
                        small,
                        FontWeight::Regular,
                        ink_g,
                    );
                }
                nx += num_w + pad * 2.;
            }
            let glyph = match kind {
                -1 => "-",
                1 => "+",
                _ => "",
            };
            if !glyph.is_empty() {
                c.draw_text(
                    glyph,
                    Point::new(
                        g.x + g.gutter - self.m.cw - pad * 0.5,
                        top + (self.m.row - self.m.text_h) * 0.5,
                    ),
                    self.m.size,
                    FontWeight::Medium,
                    ink(p.text, gutter_bg, t),
                );
            }
        });
        if kind == 2 {
            return;
        }
        let Some(text) = self.text_for(row, pane) else {
            return;
        };
        let Some((line_index, new_side)) = source_of(row, pane) else {
            return;
        };
        let tokens = self.line_tokens(new_side, line_index);
        // Intra-line ranges for edited pairs.
        let pair = match row {
            Row::Removed { old, pair: Some(n) } => Some((old.index, n.index)),
            Row::Added { new, pair: Some(o) } => Some((o.index, new.index)),
            Row::Changed {
                old: Some(o),
                new: Some(n),
            } => Some((o.index, n.index)),
            _ => None,
        };
        let word_bg = if kind == -1 {
            col.del_text
        } else {
            col.add_text
        };
        let ranges = pair
            .map(|(o, n)| {
                let (l, r) = self.model.intra(o, n);
                if new_side { r } else { l }
            })
            .unwrap_or_default();
        let ranges = chars_to_bytes(text, ranges);
        let scroll_x = if self.wrap { 0. } else { self.pane.offset().x };
        let sel = self.sel.filter(|s| s.pane == pane);
        let clip = Rect::new(g.code_x, top, g.code_w, height);
        c.push_clip(clip);
        // A wrapped line may be far taller than the view: only its rows in sight.
        let v = self.pane.viewport;
        let last = (((v.bottom() - top) / self.m.row).max(0.).ceil() as usize).min(self.rows_of(i));
        let first = (((v.y - top) / self.m.row).max(0.) as usize).min(last);
        for sub in first..last {
            let (start, end, base) = self.sub_row(i, pane, sub, text);
            let y = top + sub as f32 * self.m.row;
            let cells = visible_cells(scroll_x, g.code_w, self.m.cw);
            let (vis, vis_col) = visible(text, start..end, base, TAB, cells);
            let walked = Cell::new((vis.start, vis_col));
            let x_of = |b: usize| {
                let b = b.clamp(vis.start, vis.end);
                let (mut at, mut col) = walked.get();
                if b < at {
                    (at, col) = (vis.start, vis_col);
                }
                col = cols_after(&text[at..b], col, TAB);
                walked.set((b, col));
                g.code_x - scroll_x + (col - base) as f32 * self.m.cw
            };
            let mixed = self.mixed_row(i, pane, sub, text);
            // Left edge and width of what is between two bytes.
            let spans = |a: usize, b: usize| match &mixed {
                Some(row) => {
                    let spans = row.spans(a..b).into_iter();
                    spans.map(|(x, w)| (g.code_x - scroll_x + x, w)).collect()
                }
                None => vec![(x_of(a), x_of(b) - x_of(a))],
            };
            for r in &ranges {
                let (a, b) = (r.start.max(start), r.end.min(end));
                if a < b {
                    for (x, w) in spans(a, b) {
                        c.fill_rect(Rect::new(x, y, w, self.m.row), word_bg);
                    }
                }
            }
            if let Some(s) = sel {
                let (lo, hi) = if s.anchor <= s.head {
                    (s.anchor, s.head)
                } else {
                    (s.head, s.anchor)
                };
                if i >= lo.0 && i <= hi.0 {
                    let a = if i == lo.0 { lo.1 } else { 0 };
                    let b = if i == hi.0 { hi.1 } else { text.len() };
                    let (a, b) = (a.max(start), b.min(end));
                    if a < b || (a == b && text.is_empty()) {
                        let parts = if text.is_empty() {
                            vec![(x_of(a), self.m.cw * 0.5)]
                        } else {
                            spans(a, b)
                        };
                        for (x, w) in parts {
                            c.fill_rect(Rect::new(x, y, w, self.m.row), p.accent_soft);
                        }
                    }
                }
            }
            let text_bg = bg;
            paint_runs(
                c,
                ctx,
                &self.m,
                text,
                mixed.as_ref().map_or(vis.clone(), |_| start..end),
                vis_col,
                &tokens,
                if mixed.is_some() {
                    g.code_x - scroll_x
                } else {
                    x_of(vis.start)
                },
                y,
                TAB,
                text_bg,
                cache,
                mixed.as_ref(),
            );
        }
        c.pop_clip();
    }

    fn paint_fold(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        top: f32,
        row: &Row,
        col: &Colors,
        hovered: bool,
    ) {
        let Row::Fold {
            hidden,
            expandable,
            header,
            ..
        } = row
        else {
            return;
        };
        let t = ctx.theme;
        let p = &t.palette;
        let v = self.pane.viewport;
        let area = Rect::new(v.x, top, v.width, self.m.row);
        let bg = if hovered && *expandable {
            p.hover
        } else {
            col.fold
        };
        c.fill_rect(area, bg);
        let text = match (header, expandable) {
            (Some(h), _) if *hidden > 0 => format!("{h}  ({hidden} lines not shown)"),
            (Some(h), _) => h.clone(),
            (None, true) => format!("Show {hidden} unchanged lines"),
            (None, false) => format!("{hidden} unchanged lines"),
        };
        let small = t.type_scale.label;
        let size = copy_size(ctx).min(small.max(12.));
        let h = font::measure_text(&text, size, FontWeight::Regular).height;
        c.push_clip(area);
        c.draw_text(
            &text,
            Point::new(v.x + t.spacing.s3, top + (self.m.row - h) * 0.5),
            size,
            FontWeight::Regular,
            ink(p.muted, bg, t),
        );
        c.pop_clip();
    }
}

struct Colors {
    base: Color,
    gutter: Color,
    add: Color,
    add_gutter: Color,
    add_text: Color,
    del: Color,
    del_gutter: Color,
    del_text: Color,
    empty: Color,
    fold: Color,
}

/// The line a row shows in `pane`, and whether it is one of the new text.
fn source_of(row: &Row, pane: Pane) -> Option<(usize, bool)> {
    match (row, pane) {
        (Row::Context { old, .. }, Pane::Left) => Some((old.index, false)),
        (Row::Context { new, .. }, _) => Some((new.index, true)),
        (Row::Removed { old, .. }, _) => Some((old.index, false)),
        (Row::Added { new, .. }, _) => Some((new.index, true)),
        (Row::Changed { old: Some(o), .. }, Pane::Left) => Some((o.index, false)),
        (Row::Changed { new: Some(n), .. }, _) => Some((n.index, true)),
        _ => None,
    }
}

/// Byte ranges of the character ranges [`DiffModel::intra`] reports.
fn chars_to_bytes(s: &str, ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    if ranges.is_empty() || s.is_ascii() {
        return ranges;
    }
    // Lines this long are only ever reported whole.
    if s.len() > 10_000 {
        return std::iter::once(0..s.len()).collect();
    }
    let edges: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
    let at = |n: usize| edges.get(n).copied().unwrap_or(s.len());
    ranges.into_iter().map(|r| at(r.start)..at(r.end)).collect()
}

/// The plan held before the first rebuild.
fn panes_of(layout: DiffLayout) -> &'static [Pane] {
    if layout == DiffLayout::SideBySide {
        &[Pane::Left, Pane::Right]
    } else {
        &[Pane::Unified]
    }
}

/// Cells in a row of the narrowest pane.
fn columns(geom: &[PaneGeom; 2], layout: DiffLayout, m: Metrics) -> usize {
    let shown = geom.iter().take(panes_of(layout).len());
    let code_w = shown.map(|g| g.code_w).fold(f32::MAX, f32::min);
    ((code_w / m.cw).floor() as usize).max(8)
}

fn empty_plan() -> DisplayMap {
    DiffModel::from_texts("", "", crate::diff::DiffOptions::default()).display(
        DiffLayout::Unified,
        None,
        &HashSet::new(),
    )
}

impl Widget for DiffView {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.control_heights.md * 20.
        };
        let h = if c.max_height.is_finite() {
            c.max_height
        } else {
            // Its border goes around the lines. Without it the last line was cut off and a bar came.
            let border = ctx.theme.focus_width;
            (self.height_at(w - border, ctx) + border).max(ctx.control_height())
        };
        c.constrain(Size::new(w, h))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.m = metrics(ctx);
        let border = ctx.theme.focus_width * 0.5;
        let viewport = r.inset(crate::Insets::all(border));
        self.pane.viewport = viewport;
        self.effective = self.layout_for(viewport.width, ctx);
        self.geom = self.geometry(viewport, self.effective, self.m, ctx);
        if self.map_key.get().0 != self.effective {
            self.rebuild_map();
        }
        let resume = self.resume.take();
        if let Some(position) = &resume {
            self.reopen(position);
        }
        let cols = columns(&self.geom, self.effective, self.m);
        if self.needs_wrap || cols != self.wrap_cols {
            self.rebuild_wrap(cols);
        }
        let extra = if self.wrap {
            0.
        } else {
            let cols = match self.widest {
                Some(cols) => cols,
                None => self.max_cols(),
            };
            self.widest = Some(cols);
            let widest = cols as f32 * self.m.cw;
            let code_w = self.geom[0].code_w;
            (widest + self.m.cw * 2. - code_w).max(0.)
        };
        let content = Size::new(viewport.width + extra, self.content_height());
        self.pane.configure(viewport, content, ctx);
        if let Some(position) = &resume {
            self.resume_at(position);
        }
        let p = &ctx.theme.palette;
        LayoutNode::new(self.id, "DiffView", WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::List).named("Diff lines"))
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.surface_sunken, false)
            .with_children(self.row_nodes())
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let col = self.colors(ctx);
        let v = self.pane.viewport;
        c.push_clip(self.bounds);
        c.fill_rect(self.bounds, col.base);
        c.push_clip(v);
        let range = self.visible_rows();
        self.painted.set(range.len());
        let oy = self.pane.offset().y;
        let mut cache: Vec<(Kind, Color)> = Vec::new();
        for i in range {
            let Some(row) = self.map.row(&self.model, i) else {
                continue;
            };
            let top = v.y + self.row_top(i) - oy;
            match &row {
                Row::Fold { .. } => {
                    self.paint_fold(c, ctx, top, &row, &col, self.hovered_fold == Some(i))
                }
                _ => {
                    for &pane in self.panes() {
                        self.paint_text_pane(c, ctx, i, top, pane, &row, &col, &mut cache);
                    }
                }
            }
            if i == self.current && ctx.is_focused(self.id) {
                let h = self.rows_of(i) as f32 * self.m.row;
                c.fill_rect(Rect::new(v.x, top, t.focus_width, h), p.focus);
            }
        }
        if ctx.is_focused(self.id) {
            self.mark();
        }
        if self.effective == DiffLayout::SideBySide {
            c.fill_rect(Rect::new(self.geom[1].x - 1., v.y, 1., v.height), p.border);
        }
        c.pop_clip();
        self.pane.paint(c, ctx);
        c.stroke_rounded_rect(
            self.bounds,
            CornerRadii::all(0.),
            t.focus_width * 0.5,
            p.border,
        );
        c.pop_clip();
        if ctx.is_focus_visible(self.id) {
            focus(c, self.bounds, CornerRadii::all(t.radii.sm), t);
        }
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        let focused = ctx.is_focused(self.id);
        let axes = ScrollAxes {
            horizontal: !self.wrap,
            vertical: true,
        };
        if let Some(response) = self.pane.handle(e, axes, ctx) {
            let Some(tap) = self.pane.take_tap() else {
                return response;
            };
            self.pane.replaying(true);
            let response = tap.replay(|e| self.handle_event(e, ctx));
            self.pane.replaying(false);
            return response;
        }
        match *e {
            Event::PointerMove(pos) => {
                self.last_pointer = pos;
                let v = self.pane.viewport;
                if self.dragging {
                    if !self.still.moved(pos) {
                        return repaint;
                    }
                    let pane = self.sel.map(|s| s.pane);
                    let outside = if pos.y < v.y {
                        pos.y - v.y
                    } else if pos.y >= v.bottom() {
                        pos.y - v.bottom()
                    } else {
                        0.
                    };
                    self.auto = (outside != 0.).then_some(outside);
                    if let Some((_, row, byte)) = self.hit(
                        Point::new(pos.x, pos.y.clamp(v.y, (v.bottom() - 1.).max(v.y))),
                        pane,
                    ) {
                        if let Some(s) = &mut self.sel {
                            s.head = (row, byte);
                        }
                    }
                    return EventResponse {
                        request_tick: self.auto.is_some(),
                        cursor: Some(CursorIcon::Text),
                        ..repaint
                    };
                }
                let over = v.contains_half_open(pos) && !self.pane.on_bar(pos, ctx);
                let hover = over
                    .then(|| self.row_at(pos.y - v.y + self.pane.offset().y))
                    .filter(|&i| self.fold_key_at(i).is_some());
                let changed = hover != self.hovered_fold;
                self.hovered_fold = hover;
                let cursor = if hover.is_some() {
                    Some(CursorIcon::Pointer)
                } else {
                    over.then_some(CursorIcon::Text)
                };
                EventResponse {
                    needs_repaint: changed,
                    cursor,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
            } if self.pane.viewport.contains_half_open(pos) => {
                let i = self.row_at(pos.y - self.pane.viewport.y + self.pane.offset().y);
                self.current = i;
                self.hunk = self.map.hunk_rows().iter().position(|&r| r == i);
                if let Some(key) = self.fold_key_at(i) {
                    self.expand(key);
                    return EventResponse {
                        request_focus: true,
                        ..repaint
                    };
                }
                match self.hit(pos, None) {
                    Some((pane, row, byte)) => {
                        let anchor = match self.sel {
                            Some(s) if modifiers.shift && s.pane == pane => s.anchor,
                            _ => (row, byte),
                        };
                        self.sel = Some(Sel {
                            pane,
                            anchor,
                            head: (row, byte),
                        });
                        self.dragging = true;
                        self.still = StillPress::at(pos);
                    }
                    None => self.sel = None,
                }
                EventResponse {
                    request_focus: true,
                    cursor: Some(CursorIcon::Text),
                    ..repaint
                }
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count,
                ..
            } if self.pane.viewport.contains_half_open(pos) => {
                if let Some((pane, row, byte)) = self.hit(pos, None) {
                    let line = self
                        .map
                        .row(&self.model, row)
                        .and_then(|r| self.text_for(&r, pane).map(str::to_owned))
                        .unwrap_or_default();
                    let (a, b) = if count >= 3 {
                        (0, line.len())
                    } else {
                        let w = word_range_at(&line, byte.min(line.len()));
                        (w.start, w.end)
                    };
                    self.sel = Some(Sel {
                        pane,
                        anchor: (row, a),
                        head: (row, b),
                    });
                    self.dragging = false;
                }
                repaint
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.dragging => {
                self.dragging = false;
                self.auto = None;
                if let Some(text) = self.selected_text() {
                    self.clipboard.borrow_mut().offer_selection(&text);
                }
                repaint
            }
            Event::Tick { .. } if self.dragging => {
                if let Some(d) = self.auto {
                    let o = self.pane.offset();
                    self.pane
                        .set_offset(o.x, o.y + d.signum() * (d.abs() * 0.5 + 4.));
                    let v = self.pane.viewport;
                    let pane = self.sel.map(|s| s.pane);
                    if let Some((_, row, byte)) = self.hit(
                        Point::new(
                            self.last_pointer.x,
                            self.last_pointer.y.clamp(v.y, (v.bottom() - 1.).max(v.y)),
                        ),
                        pane,
                    ) {
                        if let Some(s) = &mut self.sel {
                            s.head = (row, byte);
                        }
                    }
                }
                EventResponse {
                    request_tick: self.auto.is_some(),
                    ..repaint
                }
            }
            Event::KeyDown { key: Key::Tab, .. } if !focused => EventResponse {
                request_focus: true,
                ..repaint
            },
            Event::KeyDown { key, modifiers, .. } if focused => {
                let page = ((self.pane.viewport.height / self.m.row) as usize).max(1);
                let last = self.map.len().saturating_sub(1);
                match key {
                    Key::Character(ch) if modifiers.primary() && ch.eq_ignore_ascii_case(&'c') => {
                        self.copy_selection();
                    }
                    Key::Character(ch) if modifiers.primary() && ch.eq_ignore_ascii_case(&'a') => {
                        self.select_all()
                    }
                    Key::ArrowDown if modifiers.alt => {
                        self.next_hunk();
                    }
                    Key::ArrowUp if modifiers.alt => {
                        self.prev_hunk();
                    }
                    Key::ArrowDown => self.move_current(self.current + 1),
                    Key::ArrowUp => self.move_current(self.current.saturating_sub(1)),
                    Key::PageDown => self.move_current(self.current + page),
                    Key::PageUp => self.move_current(self.current.saturating_sub(page)),
                    Key::Home => self.move_current(0),
                    Key::End => self.move_current(last),
                    Key::ArrowLeft | Key::ArrowRight if !self.wrap => {
                        let o = self.pane.offset();
                        let d = self.m.cw * 4.;
                        self.pane
                            .set_offset(o.x + if key == Key::ArrowRight { d } else { -d }, o.y);
                    }
                    Key::Enter => {
                        if let Some(k) = self.fold_key_at(self.current) {
                            self.expand(k);
                        }
                    }
                    Key::Escape if self.sel.is_some() => self.sel = None,
                    Key::Escape => {
                        return EventResponse {
                            release_focus: true,
                            ..repaint
                        };
                    }
                    _ => return EventResponse::IGNORED,
                }
                repaint
            }
            Event::FocusLost => {
                self.dragging = false;
                self.auto = None;
                repaint
            }
            _ => EventResponse::IGNORED,
        }
    }

    fn wants_tick(&self) -> bool {
        self.dragging && self.auto.is_some()
    }
}
