//! Syntax-highlighted code editor: line numbers, soft wrap, multi-cursor
//! editing, find and replace, undo, bracket matching and a read-only mode.
//! Only the visible rows are laid out and painted, so large files stay cheap.

use super::{
    Button, ButtonVariant, IconButton, SearchField, TextBox,
    blink::Blink,
    card::focus,
    code_surface::{
        LONG_ROW, Metrics, MixedRow, ScrollPane, metrics, mono, paint_runs, visible, visible_cells,
    },
    copy_size,
};
use crate::accessibility::AccessActionKind::{Focus, SetSelectedText, SetTextSelection, SetValue};
use crate::accessibility::text_edit::{self, TextEdit};
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    ImeEvent, Key, LayoutNode, Modifiers, MouseButton, Point, Rect, Semantics, Size, UiContext,
    Widget, WidgetId, WidgetRole,
    clipboard::{Clipboard, SystemClipboard},
    code::{
        CodeModel, Edited, Finder, Movement, RowMap, Selection, WrapMap, cols_after, line_cols,
    },
    event::is_shortcut,
    font,
    input::{CursorIcon, StillPress},
    layout_engine::ScrollAxes,
    syntax::{Highlighter, Kind, Lang, LineSource},
    text::Affinity,
    widgets::icon::{IconButtonVariant, IconName, draw_icon},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    ops::Range,
    rc::Rc,
};

const BRACKET_SCAN: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FindFocus {
    None,
    Query,
    Replace,
}

struct Lines<'a>(&'a CodeModel);
impl LineSource for Lines<'_> {
    fn line_count(&self) -> usize {
        self.0.doc().line_count()
    }
    fn line(&self, i: usize) -> &str {
        self.0.doc().line(i)
    }
}

struct Bar {
    open: bool,
    replace: bool,
    focus: FindFocus,
    query: SearchField,
    with: TextBox,
    toggle: IconButton,
    prev: IconButton,
    next: IconButton,
    close: IconButton,
    case: Button,
    word: Button,
    replace_one: Button,
    replace_all: Button,
    rect: Rect,
    count: Rect,
    query_rect: Rect,
    with_rect: Rect,
}

/// A code editor over a [`CodeModel`].
///
/// Shortcuts use the platform primary key (Cmd on macOS, Ctrl elsewhere):
/// A, C, X, V, Z (Shift redoes), F find, H replace, G / Shift+G next and previous
/// match, D add next occurrence, Shift+L select all occurrences, `/` toggle
/// comment, `]` and `[` indent and outdent, and with Alt or Shift unfold and fold;
/// Primary+Alt+Up/Down adds a cursor above or below; Alt+click adds a cursor; Alt+C and
/// Alt+W toggle match case and whole word while the find bar has focus.
///
/// Lines indented under another fold away with the arrow beside its number, on a phone with a
/// tap anywhere on the number. What a fold hides stays in the text, and finding it opens the fold.
pub struct CodeEditor {
    id: WidgetId,
    bounds: Rect,
    model: CodeModel,
    hl: RefCell<Highlighter>,
    wrap_map: WrapMap,
    /// Lines the person folded away, each under the line before it. One can lie in another.
    folds: Vec<Range<usize>>,
    /// The pointer is over the line numbers, which shows what can be folded.
    over_gutter: bool,
    wrap: bool,
    numbers: bool,
    read_only: bool,
    changed: bool,
    finder: Finder,
    bar: Bar,
    pane: ScrollPane,
    m: Metrics,
    gutter: f32,
    text_x: f32,
    text_w: f32,
    wrap_cols: Option<usize>,
    max_cols: Cell<usize>,
    /// Which letter the caret at an offset belongs to, where two directions meet.
    side: Option<(usize, Affinity)>,
    /// Lines already counted into `max_cols`, at one document revision.
    measured: RefCell<(u64, HashSet<usize>)>,
    blink: Blink,
    ticking: bool,
    dragging: bool,
    still: StillPress,
    /// A button went down outside the find bar and has not come up yet.
    pressed_code: bool,
    origin: Option<Range<usize>>,
    auto: Option<f32>,
    /// Escape was pressed, so the next Tab leaves instead of indenting.
    leaving: bool,
    last_pointer: Point,
    /// The text being composed and its caret in bytes.
    preedit: Option<(String, usize)>,
    /// Selections from before a composition selected the range it replaces.
    preedit_prior: Option<Vec<Selection>>,
    clipboard: Rc<RefCell<dyn Clipboard>>,
    painted: Cell<usize>,
    reveal: bool,
}

/// Syntax colours resolved for one background.
type ColorCache = Vec<(Kind, Color)>;

impl CodeEditor {
    /// Creates an editor over `text`, highlighted as `lang`.
    #[must_use]
    pub fn new(text: impl Into<String>, lang: Lang) -> Self {
        let model = CodeModel::new(text, lang);
        let mut wrap_map = WrapMap::new(model.tab_width());
        wrap_map.rebuild(model.doc(), None);
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            hl: RefCell::new(Highlighter::new(lang)),
            wrap_map,
            folds: Vec::new(),
            over_gutter: false,
            model,
            wrap: false,
            numbers: true,
            read_only: false,
            changed: false,
            finder: Finder::new(),
            bar: Bar {
                open: false,
                replace: false,
                focus: FindFocus::None,
                query: SearchField::new().with_placeholder("Find"),
                with: TextBox::new()
                    .with_label("Replacement text")
                    .with_placeholder("Replace"),
                toggle: IconButton::new(IconName::ChevronRight, "Toggle replace")
                    .with_variant(IconButtonVariant::Ghost),
                prev: IconButton::new(IconName::ChevronUp, "Previous match")
                    .with_variant(IconButtonVariant::Ghost),
                next: IconButton::new(IconName::ChevronDown, "Next match")
                    .with_variant(IconButtonVariant::Ghost),
                close: IconButton::new(IconName::Close, "Close find")
                    .with_variant(IconButtonVariant::Ghost),
                case: Button::new("Aa").with_variant(ButtonVariant::Ghost),
                word: Button::new("Word").with_variant(ButtonVariant::Ghost),
                replace_one: Button::new("Replace").with_variant(ButtonVariant::Secondary),
                replace_all: Button::new("All").with_variant(ButtonVariant::Secondary),
                rect: Rect::ZERO,
                count: Rect::ZERO,
                query_rect: Rect::ZERO,
                with_rect: Rect::ZERO,
            },
            pane: ScrollPane::new(),
            m: Metrics {
                size: 13.,
                cw: 8.,
                row: 20.,
                text_h: 16.,
            },
            gutter: 0.,
            text_x: 0.,
            text_w: 0.,
            wrap_cols: None,
            max_cols: Cell::new(0),
            side: None,
            measured: RefCell::default(),
            blink: Blink::default(),
            ticking: false,
            dragging: false,
            still: StillPress::default(),
            pressed_code: false,
            origin: None,
            auto: None,
            leaving: false,
            last_pointer: Point::ZERO,
            preedit: None,
            preedit_prior: None,
            clipboard: Rc::new(RefCell::new(SystemClipboard::new())),
            painted: Cell::new(0),
            reveal: false,
        }
    }

    /// Makes the editor read-only: selection, copy and find work, edits do not.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.set_read_only(read_only);
        self
    }

    /// Shows or hides the line-number gutter.
    #[must_use]
    pub fn line_numbers(mut self, show: bool) -> Self {
        self.numbers = show;
        self
    }

    /// Wraps long lines at the viewport edge.
    #[must_use]
    pub fn wrapped(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Uses an application-supplied clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Rc::new(RefCell::new(clipboard));
        self
    }

    /// Sets read-only mode.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
        if read_only {
            self.bar.replace = false;
            if self.bar.focus == FindFocus::Replace {
                self.bar.focus = FindFocus::Query;
            }
        }
    }

    /// Turns soft wrap on or off.
    pub fn set_wrap(&mut self, wrap: bool) {
        self.wrap = wrap;
        self.wrap_cols = None;
        self.wrap_map.rebuild(self.model.doc(), None);
    }

    /// Changes the highlighted language.
    pub fn set_language(&mut self, lang: Lang) {
        self.model.set_lang(lang);
        self.hl.borrow_mut().set_lang(lang);
    }

    /// Replaces all text, clearing history and selections.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.model.set_text(text);
        self.max_cols.set(0);
        self.measured.replace(Default::default());
        self.after_edit(false);
        self.pane.set_offset(0., 0.);
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> &str {
        self.model.text()
    }

    /// The model, for selections, position queries and undo state.
    #[must_use]
    pub fn model(&self) -> &CodeModel {
        &self.model
    }

    /// The find state.
    #[must_use]
    pub fn finder(&self) -> &Finder {
        &self.finder
    }

    /// `true` once if the text changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Lines painted by the last paint, for virtualisation checks.
    #[must_use]
    pub fn painted_rows(&self) -> usize {
        self.painted.get()
    }

    /// Current scroll offset.
    #[must_use]
    pub fn scroll_offset(&self) -> Point {
        self.pane.offset()
    }

    /// `true` while the find bar is shown.
    #[must_use]
    pub fn find_open(&self) -> bool {
        self.bar.open
    }

    /// Opens the find bar (with the replace row when `replace` and editable),
    /// seeding the query from a single-line selection.
    pub fn open_find(&mut self, replace: bool) {
        let p = self.model.primary();
        if !p.is_empty() {
            let t = self.model.doc().slice(p.range());
            if !t.contains('\n') {
                self.bar.query.set_value(t);
            }
        }
        self.bar.open = true;
        self.bar.replace = replace && !self.read_only;
        self.bar.focus = FindFocus::Query;
        self.sync_find(false);
    }

    /// Opens the find bar with `query` already entered and selects the first
    /// match at or after the caret.
    pub fn find_for(&mut self, query: &str) {
        self.bar.query.set_value(query);
        self.bar.open = true;
        self.bar.focus = FindFocus::Query;
        self.sync_find(true);
    }

    /// Closes the find bar and returns focus to the text.
    pub fn close_find(&mut self) {
        self.bar.open = false;
        self.bar.focus = FindFocus::None;
    }

    /// Selects and scrolls to one-based `line`.
    pub fn goto_line(&mut self, line: usize) {
        let l = line.clamp(1, self.model.doc().line_count()) - 1;
        self.model
            .set_selections(vec![Selection::caret(self.model.doc().line_start(l))]);
        self.reveal = true;
    }

    /// Viewport position of byte `offset`, valid after layout. `None` when
    /// outside the laid-out viewport rows.
    #[must_use]
    pub fn point_of(&self, offset: usize) -> Option<Point> {
        let (row, x) = self.place_of(offset);
        let y = self.pane.viewport.y + row as f32 * self.m.row - self.pane.offset().y;
        let x = self.text_x + x - self.scroll_x();
        let v = self.pane.viewport;
        (y >= v.y - self.m.row && y <= v.bottom() && x >= v.x && x <= v.right())
            .then(|| Point::new(x, y))
    }

    /// The part of the text assistive technology gets: all of it, or what is on screen when
    /// it is too large to hand over on every frame.
    fn exported(&self) -> Range<usize> {
        const WHOLE: usize = 64 * 1024;
        let len = self.model.doc().len();
        if len <= WHOLE {
            0..len
        } else {
            self.visible_range()
        }
    }

    /// The text on screen: bounded however large the document or its lines are.
    fn visible_range(&self) -> Range<usize> {
        const MOST: usize = 4096;
        let doc = self.model.doc();
        let first = (self.pane.offset().y / self.m.row) as usize;
        let rows = (self.pane.viewport.height / self.m.row).ceil() as usize;
        let last = (first + rows).min(self.wrap_map.total_rows().saturating_sub(1));
        let at = |row: usize| {
            let (line, sub) = self.wrap_map.line_at_row(row);
            (doc.line_start(line), self.wrap_map.row_span(doc, line, sub))
        };
        let (line, span) = at(first.min(last));
        let start = line + span.start;
        let (line, span) = at(last);
        let mut end = (line + span.end).min(start.saturating_add(MOST)).max(start);
        while !doc.text().is_char_boundary(end) {
            end -= 1;
        }
        start..end
    }

    /// Applies an edit from assistive technology with the commands typing uses. Its ranges
    /// count from the start of [`Self::exported`].
    fn accessible_edit(&mut self, edit: TextEdit) -> bool {
        let part = self.exported();
        let whole = part.len() == self.model.doc().len();
        if self.preedit.is_some() || self.preedit_prior.is_some() {
            self.end_composition();
        }
        match edit {
            TextEdit::Select(range) => {
                let place = |at: usize| part.start.saturating_add(at).min(part.end);
                self.model.select(place(range.start)..place(range.end));
                self.reveal = true;
                self.blink.restart();
            }
            _ if self.read_only => return false,
            TextEdit::Insert(text) if text.is_empty() => {
                self.edit(|m| m.insert_literal("", false));
            }
            TextEdit::Insert(text) => {
                self.edit(|m| m.insert(&text));
            }
            TextEdit::Replace(_) if !whole => return false,
            TextEdit::Replace(text) => {
                if self.text() == text {
                    self.model.select(text.len()..text.len());
                } else {
                    self.edit(|m| m.replace_ranges(&[part], &text));
                }
            }
        }
        true
    }

    fn scroll_x(&self) -> f32 {
        if self.wrap { 0. } else { self.pane.offset().x }
    }

    // ---- model plumbing ---------------------------------------------------

    fn after_edit(&mut self, user: bool) {
        let edits = self.model.take_edits();
        if edits.is_empty() {
            return;
        }
        for edit in &edits {
            self.move_folds(*edit);
        }
        self.hide_folds();
        if edits.len() == 1 && self.wrap_map.cols().is_some() {
            self.wrap_map.apply_edit(self.model.doc(), edits[0]);
        } else {
            self.wrap_map.rebuild(self.model.doc(), self.wrap_cols);
        }
        let first = edits
            .iter()
            .map(|e: &Edited| e.first_line)
            .min()
            .unwrap_or(0);
        self.hl.borrow_mut().invalidate_from(first);
        if user {
            self.changed = true;
        }
        self.finder
            .update(self.model.doc(), self.model.primary().range().start);
        self.preedit = None;
        self.preedit_prior = None;
        self.reveal = true;
        self.blink.restart();
    }

    /// Shows `text` as the composition. A replacement range is selected rather than removed,
    /// so committing overwrites it and cancelling leaves the document as it was.
    fn compose(
        &mut self,
        text: &str,
        selection: Option<&Range<usize>>,
        replacement: Option<&Range<usize>>,
    ) {
        if text.is_empty() {
            self.end_composition();
            return;
        }
        if let (Some(r), false) = (replacement, self.read_only) {
            if self.preedit_prior.is_none() {
                let mut prior = self.model.selections().to_vec();
                prior.push(self.model.primary()); // the last one given is primary
                self.preedit_prior = Some(prior);
            }
            self.model.select(r.start..r.end.max(r.start));
            self.reveal = true;
        }
        let caret = selection
            .map(|r| r.end)
            .filter(|&at| text.is_char_boundary(at))
            .unwrap_or(text.len());
        self.preedit = Some((text.to_owned(), caret));
        self.blink.restart();
    }

    fn composed_width(&self, text: &str) -> f32 {
        mono(|| font::measure_text(text, self.m.size, FontWeight::Regular).width)
    }

    /// Who goes elsewhere in the middle of a word keeps it.
    fn settle_composition(&mut self) {
        self.preedit_prior = None;
        if let Some((text, _)) = self.preedit.take() {
            self.edit(|m| m.insert_literal(&text, false));
        }
    }

    /// Drops an uncommitted composition.
    fn end_composition(&mut self) {
        self.preedit = None;
        if let Some(prior) = self.preedit_prior.take() {
            self.model.set_selections(prior);
        }
    }

    fn paste(&mut self, text: &str) {
        if !text.is_empty() {
            let text = text.replace("\r\n", "\n");
            let text = text.replace('\n', self.model.doc().eol());
            self.edit(|m| m.insert_literal(&text, false));
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut CodeModel) -> bool) -> bool {
        if self.read_only {
            return false;
        }
        let done = f(&mut self.model);
        self.after_edit(true);
        done
    }

    fn reveal_caret(&mut self) {
        self.reveal = false;
        self.unfold_carets();
        let (row, cx) = self.place_of(self.model.primary().head);
        let top = row as f32 * self.m.row;
        let ox = self.pane.offset().x;
        let mut x = ox;
        if !self.wrap {
            let margin = self.m.cw * 4.;
            if cx < ox + margin {
                x = (cx - margin).max(0.);
            } else if cx + self.m.cw > ox + self.text_w - margin {
                x = cx + self.m.cw + margin - self.text_w;
            }
        }
        self.pane.reveal_lines(x, top, top + self.m.row);
    }

    fn reveal_range(&mut self, r: Range<usize>) {
        self.model.select(r);
        self.reveal_caret();
    }

    // ---- folding ------------------------------------------------------------

    /// The cells `line` is indented by, `None` for one without text.
    fn indent_of(&self, line: usize) -> Option<usize> {
        let text = self.model.doc().line(line);
        let body = text.trim_start();
        let indent = &text[..text.len() - body.len()];
        (!body.is_empty()).then(|| line_cols(indent, self.wrap_map.tab()))
    }

    /// Whether the lines after `line` are indented under it.
    fn can_fold(&self, line: usize) -> bool {
        let Some(own) = self.indent_of(line) else {
            return false;
        };
        (line + 1..self.model.doc().line_count())
            .find_map(|l| self.indent_of(l))
            .is_some_and(|next| next > own)
    }

    /// The lines indented under `line`, without empty ones at their end.
    fn under(&self, line: usize) -> Option<Range<usize>> {
        let own = self.indent_of(line)?;
        let mut end = line + 1;
        for l in line + 1..self.model.doc().line_count() {
            match self.indent_of(l) {
                Some(indent) if indent <= own => break,
                Some(_) => end = l + 1,
                None => {}
            }
        }
        (end > line + 1).then_some(line + 1..end)
    }

    /// Whether the lines under `line` are folded away. The first line is 1.
    #[must_use]
    pub fn is_folded(&self, line: usize) -> bool {
        self.folds.iter().any(|f| f.start == line)
    }

    /// Folds away the lines indented under `line`, or shows them again. The first line is 1.
    /// False where nothing is indented under it.
    pub fn toggle_fold(&mut self, line: usize) -> bool {
        let Some(line) = line.checked_sub(1) else {
            return false;
        };
        let count = self.folds.len();
        self.folds.retain(|f| f.start != line + 1);
        if self.folds.len() == count {
            let Some(lines) = self.under(line) else {
                return false;
            };
            self.folds.push(lines);
        }
        self.folded();
        true
    }

    /// Folds everything that is indented under a line at the left edge.
    pub fn fold_all(&mut self) {
        self.folds.clear();
        let mut line = 0;
        while line < self.model.doc().line_count() {
            line = match self.under(line) {
                Some(lines) => {
                    let end = lines.end;
                    self.folds.push(lines);
                    end
                }
                None => line + 1,
            };
        }
        self.folded();
    }

    /// Shows every line again.
    pub fn unfold_all(&mut self) {
        self.folds.clear();
        self.folded();
    }

    /// After a fold changed: hides its lines and takes the caret out of them.
    fn folded(&mut self) {
        self.hide_folds();
        let doc = self.model.doc();
        let sels: Vec<Selection> = self
            .model
            .selections()
            .iter()
            .map(|s| Selection {
                anchor: self.wrap_map.shown(doc, s.anchor),
                head: self.wrap_map.shown(doc, s.head),
            })
            .collect();
        if sels != self.model.selections() {
            self.model.set_selections(sels);
            self.reveal = true;
        }
    }

    /// Folds or unfolds at the caret: its own line, or the nearest above that holds it.
    fn fold_at_caret(&mut self, fold: bool) {
        let caret = self.model.doc().line_of(self.model.primary().head);
        let mut inner = usize::MAX;
        for line in (0..=caret).rev() {
            let Some(indent) = self.indent_of(line).filter(|&i| i < inner) else {
                continue;
            };
            if self.can_fold(line) && self.is_folded(line + 1) != fold {
                self.toggle_fold(line + 1);
                return;
            }
            inner = indent;
        }
    }

    fn hide_folds(&mut self) {
        self.folds
            .sort_by_key(|f| (f.start, std::cmp::Reverse(f.end)));
        let mut hidden: Vec<Range<usize>> = Vec::new();
        for fold in &self.folds {
            match hidden.last_mut() {
                Some(last) if fold.start < last.end => last.end = last.end.max(fold.end),
                _ => hidden.push(fold.clone()),
            }
        }
        self.wrap_map.hide(hidden);
    }

    /// Carries the folds along with an edit. One whose lines changed opens.
    fn move_folds(&mut self, edit: Edited) {
        let (first, end) = (edit.first_line, edit.first_line + edit.old_lines);
        self.folds.retain_mut(|fold| {
            let same = edit.old_lines == edit.new_lines;
            if first >= fold.end || (same && end <= fold.start) {
                return true;
            }
            if end >= fold.start {
                return false;
            }
            fold.start = fold.start + edit.new_lines - edit.old_lines;
            fold.end = fold.end + edit.new_lines - edit.old_lines;
            true
        });
    }

    /// Opens what hides a caret: a match, a line to go to, a change that was undone.
    fn unfold_carets(&mut self) {
        let doc = self.model.doc();
        let heads = self.model.selections().iter().map(|s| doc.line_of(s.head));
        let lines: Vec<usize> = heads
            .filter(|&l| self.wrap_map.hidden_at(l).is_some())
            .collect();
        if !lines.is_empty() {
            self.folds
                .retain(|fold| !lines.iter().any(|l| fold.contains(l)));
            self.hide_folds();
        }
    }

    /// The mark after a folded line that stands for its hidden lines.
    fn rest_mark(&self, line: usize) -> Rect {
        let (row, x) = self.place_of(self.model.doc().line_range(line).end);
        Rect::new(
            self.text_x + x - self.scroll_x() + self.m.cw,
            self.pane.viewport.y + row as f32 * self.m.row - self.pane.offset().y,
            self.m.cw * 3.,
            self.m.row,
        )
    }

    /// The line a press at `pos` folds or unfolds.
    fn fold_pressed(&self, pos: Point, ctx: &UiContext<'_>) -> Option<usize> {
        let v = self.pane.viewport;
        let row = ((pos.y - v.y + self.pane.offset().y).max(0.) / self.m.row) as usize;
        if row >= self.wrap_map.total_rows() {
            return None;
        }
        let (line, sub) = self.wrap_map.line_at_row(row);
        let folded = self.is_folded(line + 1);
        let gutter = v.x + self.gutter;
        // A finger gets the number as well.
        let from = if ctx.compact {
            v.x
        } else {
            gutter - self.m.cw * 3.0
        };
        let beside = self.numbers
            && (from..gutter).contains(&pos.x)
            && sub == 0
            && (folded || self.can_fold(line));
        let rest = folded && pos.x >= gutter && self.rest_mark(line).contains_half_open(pos);
        (beside || rest).then_some(line)
    }

    // ---- find -------------------------------------------------------------

    fn sync_find(&mut self, select: bool) {
        self.finder.set_query(self.bar.query.value());
        self.finder.set_options(self.finder.options());
        let near = self.model.primary().range().start;
        self.finder.update(self.model.doc(), near);
        if select {
            self.finder.seek(near);
            if let Some(m) = self.finder.current_match() {
                self.reveal_range(m);
            }
        }
    }

    fn find_step(&mut self, forward: bool) {
        self.finder
            .update(self.model.doc(), self.model.primary().range().end);
        let m = if forward {
            self.finder.forward()
        } else {
            self.finder.backward()
        };
        if let Some(m) = m {
            self.reveal_range(m);
        }
    }

    fn toggle_option(&mut self, case: bool) {
        let mut o = self.finder.options();
        if case {
            o.case_sensitive = !o.case_sensitive;
        } else {
            o.whole_word = !o.whole_word;
        }
        self.finder.set_options(o);
        let near = self.model.primary().range().start;
        self.finder.update(self.model.doc(), near);
    }

    fn replace_current(&mut self) {
        if self.read_only {
            return;
        }
        let with = self.bar.with.value().to_owned();
        let Some(m) = self.finder.current_match() else {
            return;
        };
        // Replace only when the match is what is selected; otherwise select it first.
        if self.model.primary().range() != m {
            self.reveal_range(m);
            return;
        }
        self.edit(|model| model.replace_ranges(&[m], &with));
        // after_edit already found the first match after the replacement.
        if let Some(next) = self.finder.current_match() {
            self.reveal_range(next);
        }
    }

    fn replace_all(&mut self) {
        let with = self.bar.with.value().to_owned();
        if self.finder.truncated() {
            if let Some((span, text)) = self.finder.replace_span(self.model.doc(), &with) {
                self.edit(|model| model.replace_ranges(&[span], &text));
            }
        } else {
            let ranges = self.finder.matches().to_vec();
            self.edit(|model| model.replace_ranges(&ranges, &with));
        }
    }

    // ---- hit testing --------------------------------------------------------

    /// The row of byte `offset` and how far from its start a caret there stands.
    fn place_of(&self, offset: usize) -> (usize, f32) {
        let doc = self.model.doc();
        let offset = self.wrap_map.shown(doc, offset);
        let (row, col) = self.wrap_map.row_col(doc, offset);
        let (line, sub) = self.wrap_map.line_at_row(row);
        let x = match self.mixed_row(line, sub) {
            Some(mixed) => mixed.caret(offset - doc.line_start(line), self.side_of(offset)),
            None => col as f32 * self.m.cw,
        };
        (row, x)
    }

    fn side_of(&self, offset: usize) -> Option<Affinity> {
        self.side.filter(|s| s.0 == offset).map(|s| s.1)
    }

    fn mixed_row(&self, line: usize, sub: usize) -> Option<MixedRow> {
        let doc = self.model.doc();
        let span = self.wrap_map.row_span(doc, line, sub);
        if span.len() > LONG_ROW {
            return None;
        }
        let base = self.wrap_map.row_start_col(line, sub);
        // The marks of Markdown stand inside of sentences, which stay whole.
        let prose = self.hl.borrow().lang() == Lang::Markdown;
        let tokens = || {
            if prose {
                return Vec::new();
            }
            self.hl.borrow_mut().tokens(&Lines(&self.model), line)
        };
        let (text, tab) = (doc.line(line), self.wrap_map.tab());
        MixedRow::new(text, span, base, tab, self.m.size, tokens)
    }

    /// Moves the caret one letter to the left or right as the eyes see it. False where that is
    /// the order of the text.
    fn step_mixed(&mut self, right: bool, extend: bool) -> bool {
        let caret = self.model.primary();
        let line = self.model.doc().line_of(caret.head);
        if self.model.selections().len() > 1 || self.wrap_map.hidden_at(line).is_some() {
            return false;
        }
        let doc = self.model.doc();
        let (row, _) = self.wrap_map.row_col(doc, caret.head);
        let (line, sub) = self.wrap_map.line_at_row(row);
        let start = doc.line_start(line);
        let Some(mixed) = self.mixed_row(line, sub) else {
            return false;
        };
        let to = if extend || caret.is_empty() {
            let side = self.side_of(caret.head);
            let Some(to) = mixed.step(caret.head - start, side, right) else {
                return false;
            };
            to
        } else {
            let range = caret.range();
            if range.start < start || range.end > start + doc.line(line).len() {
                return false;
            }
            let ends = [
                (range.start - start, Affinity::Downstream),
                (range.end - start, Affinity::Upstream),
            ];
            let [from, to] = ends.map(|(byte, side)| mixed.caret(byte, Some(side)));
            if right == (to >= from) {
                ends[1]
            } else {
                ends[0]
            }
        };
        self.side = Some((start + to.0, to.1));
        self.model.place(start + to.0, extend);
        true
    }

    fn hit(&mut self, pos: Point) -> usize {
        let (offset, side) = self.hit_side(pos);
        self.side = side.map(|side| (offset, side));
        offset
    }

    fn hit_side(&self, pos: Point) -> (usize, Option<Affinity>) {
        let v = self.pane.viewport;
        let doc = self.model.doc();
        let y = (pos.y - v.y + self.pane.offset().y).max(0.);
        let row = ((y / self.m.row) as usize).min(self.wrap_map.total_rows().saturating_sub(1));
        let (line, sub) = self.wrap_map.line_at_row(row);
        let x = pos.x - self.text_x + self.scroll_x();
        if let Some(mixed) = self.mixed_row(line, sub) {
            let (byte, side) = mixed.hit(x);
            return (doc.line_start(line) + byte, Some(side));
        }
        (self.wrap_map.hit(doc, line, sub, x / self.m.cw), None)
    }

    fn drag_to(&mut self, offset: usize) {
        match self.origin.clone() {
            Some(o) if offset < o.start => self.model.set_primary(Selection {
                anchor: o.end,
                head: offset,
            }),
            Some(o) => self.model.set_primary(Selection {
                anchor: o.start,
                head: offset.max(o.end),
            }),
            None => self.model.place(offset, true),
        }
    }

    // ---- painting helpers -------------------------------------------------

    fn match_bracket(&self) -> Option<(usize, usize)> {
        let p = self.model.primary();
        if !p.is_empty() {
            return None;
        }
        let t = self.model.text().as_bytes();
        let at = |i: usize| t.get(i).copied();
        let (pos, ch) = [p.head.checked_sub(1), Some(p.head)]
            .into_iter()
            .flatten()
            .find_map(|i| at(i).filter(|c| b"()[]{}".contains(c)).map(|c| (i, c)))?;
        let (open, close, fwd) = match ch {
            b'(' => (b'(', b')', true),
            b'[' => (b'[', b']', true),
            b'{' => (b'{', b'}', true),
            b')' => (b'(', b')', false),
            b']' => (b'[', b']', false),
            _ => (b'{', b'}', false),
        };
        let mut depth = 0i32;
        let range: Box<dyn Iterator<Item = usize>> = if fwd {
            Box::new(pos..t.len().min(pos + BRACKET_SCAN))
        } else {
            Box::new((pos.saturating_sub(BRACKET_SCAN)..=pos).rev())
        };
        for i in range {
            let c = t[i];
            if c == open {
                depth += if fwd { 1 } else { -1 };
            } else if c == close {
                depth += if fwd { -1 } else { 1 };
            }
            if depth == 0 {
                return Some((pos, i));
            }
        }
        None
    }

    fn colors(&self, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        (p.surface_sunken, p.surface_sunken.mix(p.text, 0.05))
    }

    fn caret_visible(&self, ctx: &UiContext<'_>) -> bool {
        ctx.is_focused(self.id)
            && self.bar.focus == FindFocus::None
            && (ctx.theme.motion.reduced || self.blink.shown())
    }

    fn needs_blink(&self, ctx: &UiContext<'_>) -> bool {
        ctx.is_focused(self.id) && self.bar.focus == FindFocus::None && !ctx.theme.motion.reduced
    }

    fn update_tick(&mut self, ctx: &UiContext<'_>) {
        self.ticking = self.needs_blink(ctx) || self.auto.is_some();
    }
}

fn word_mod(m: Modifiers) -> bool {
    m.alt || m.ctrl
}

impl Widget for CodeEditor {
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
            // As high as what folds leave of it, and its border.
            metrics(ctx).row * self.wrap_map.total_rows().min(40) as f32 + ctx.theme.focus_width
        };
        c.constrain(Size::new(w, h.max(ctx.control_height() * 2.)))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.m = metrics(ctx);
        let t = ctx.theme;
        let p = &t.palette;
        let h = ctx.control_height();
        let gap = t.spacing.s1;
        let mut children = Vec::new();
        let mut top = r.y;
        self.bar.rect = Rect::ZERO;
        if self.bar.open {
            let b = &mut self.bar;
            let pad = t.spacing.s2;
            let area_x = r.x + pad;
            let area_w = (r.width - pad * 2.).max(0.);
            let btn = |label: &str| {
                font::measure_text(label, copy_size(ctx), FontWeight::Medium).width
                    + t.spacing.s4 * 2.
            };
            let mut y = r.y + pad;
            let mut x = area_x;
            let right = area_x + area_w;
            let place = |x: &mut f32, y: &mut f32, w: f32| -> Rect {
                if *x + w > right + 0.5 && *x > area_x {
                    *x = area_x;
                    *y += h + gap;
                }
                let rect = Rect::new(*x, *y, w.min(area_w), h);
                *x += w + gap;
                rect
            };
            let mut nodes: Vec<LayoutNode> = Vec::new();
            if !self.read_only {
                let rc = place(&mut x, &mut y, h);
                nodes.push(b.toggle.layout(rc, ctx));
            }
            let count_w =
                font::measure_text("10000+ of 10000+", copy_size(ctx), FontWeight::Regular).width;
            let fixed = h * 3. + gap * 3. + btn("Aa") + btn("Word") + count_w + gap * 4.;
            let q_w = (right - x - fixed).max(h * 4.);
            let qr = place(&mut x, &mut y, q_w);
            b.query_rect = qr;
            nodes.push(b.query.layout(qr, ctx));
            b.count = place(&mut x, &mut y, count_w);
            for (btn_w, which) in [(btn("Aa"), 0), (btn("Word"), 1)] {
                let rc = place(&mut x, &mut y, btn_w);
                let options = self.finder.options();
                let (mut node, name, on) = if which == 0 {
                    let node = b.case.layout(rc, ctx);
                    (node, "Match case", options.case_sensitive)
                } else {
                    (b.word.layout(rc, ctx), "Whole word", options.whole_word)
                };
                node.semantics = node.semantics.map(|s| s.named(name).pressed(on));
                nodes.push(node);
            }
            for which in 0..3 {
                let rc = place(&mut x, &mut y, h);
                nodes.push(match which {
                    0 => b.prev.layout(rc, ctx),
                    1 => b.next.layout(rc, ctx),
                    _ => b.close.layout(rc, ctx),
                });
            }
            if b.replace && !self.read_only {
                x = area_x;
                y += h + gap;
                let rw = (right - area_x - btn("Replace") - btn("All") - gap * 2.).max(h * 4.);
                let rc = place(&mut x, &mut y, rw);
                b.with_rect = rc;
                nodes.push(b.with.layout(rc, ctx));
                let rc = place(&mut x, &mut y, btn("Replace"));
                nodes.push(b.replace_one.layout(rc, ctx));
                let rc = place(&mut x, &mut y, btn("All"));
                nodes.push(b.replace_all.layout(rc, ctx));
            }
            let bottom = y + h + pad;
            b.rect = Rect::new(r.x, r.y, r.width, bottom - r.y);
            top = bottom;
            b.toggle.set_pressed(b.replace);
            let on = |v: bool| {
                if v {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                }
            };
            b.case.set_variant(on(self.finder.options().case_sensitive));
            b.word.set_variant(on(self.finder.options().whole_word));
            children.extend(nodes);
        }
        let digits = self.model.doc().line_count().to_string().len().max(3);
        self.gutter = if self.numbers {
            digits as f32 * self.m.cw + t.spacing.s3 * 2. + t.spacing.s2
        } else {
            t.spacing.s2
        };
        let border = t.focus_width * 0.5;
        let viewport = Rect::new(
            r.x + border,
            top,
            r.width - border * 2.,
            (r.bottom() - top - border).max(0.),
        );
        self.text_x = viewport.x + self.gutter + t.spacing.s2;
        self.text_w = (viewport.right() - self.text_x).max(self.m.cw);
        let cols = self
            .wrap
            .then(|| ((self.text_w / self.m.cw).floor() as usize).max(8));
        if cols != self.wrap_cols || self.wrap_map.cols() != cols {
            self.wrap_cols = cols;
            self.wrap_map.rebuild(self.model.doc(), cols);
        }
        let content_w = if self.wrap {
            viewport.width
        } else {
            self.gutter + t.spacing.s2 + (self.max_cols.get() + 2) as f32 * self.m.cw
        };
        let content = Size::new(content_w, self.wrap_map.total_rows() as f32 * self.m.row);
        self.pane.configure(viewport, content, ctx);
        if self.reveal {
            self.reveal_caret();
        }
        self.update_tick(ctx);
        let part = self.exported();
        let selected = self.model.primary().range();
        let mut actions = vec![Focus, SetTextSelection];
        if !self.read_only {
            actions.push(SetSelectedText);
            if part.len() == self.model.doc().len() {
                actions.push(SetValue);
            }
        }
        let mut semantics = Semantics::new(AccessRole::MultilineTextBox)
            .named("Code editor")
            .with_text_value(self.model.doc().slice(part.clone()))
            .read_only(self.read_only)
            .with_actions(&actions);
        if !self.read_only {
            semantics = semantics.described("Escape, then Tab, leaves the editor");
        }
        // The caret can be out of the part that is handed over.
        if part.start <= selected.start && selected.end <= part.end {
            semantics = semantics
                .with_text_selection(selected.start - part.start..selected.end - part.start);
        }
        LayoutNode::new(self.id, "CodeEditor", WidgetRole::Surface, r)
            .with_semantics(semantics)
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.surface_sunken, false)
            .with_children(children)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let (base, hot) = self.colors(ctx);
        let v = self.pane.viewport;
        let doc = self.model.doc();
        let tab = self.wrap_map.tab();
        c.push_clip(self.bounds);
        c.fill_rect(self.bounds, base);
        c.push_clip(v);
        c.fill_rect(Rect::new(v.x, v.y, self.gutter, v.height), p.surface);
        c.fill_rect(
            Rect::new(
                v.x + self.gutter - t.focus_width * 0.5,
                v.y,
                t.focus_width * 0.5,
                v.height,
            ),
            p.border_subtle,
        );
        let oy = self.pane.offset().y;
        let first_row = (oy / self.m.row) as usize;
        let last_row =
            (((oy + v.height) / self.m.row).ceil() as usize).min(self.wrap_map.total_rows());
        self.painted.set(last_row.saturating_sub(first_row));
        let ox = self.scroll_x();
        let primary = self.model.primary();
        let caret_line = doc.line_of(primary.head);
        let sels = self.model.selections();
        let bracket = self.match_bracket();
        let current_find = self.finder.current_match();
        let (mut cache, mut hot_cache): (ColorCache, ColorCache) = (Vec::new(), Vec::new());
        let small = t.type_scale.label;
        let focused = ctx.is_focused(self.id) && self.bar.focus == FindFocus::None;
        if focused && crate::input::marks::wanted() {
            let at = |offset: usize| {
                let (row, col) = self.wrap_map.row_col(doc, offset);
                let x = self.text_x - ox + col as f32 * self.m.cw;
                Rect::new(x, v.y + row as f32 * self.m.row - oy, 0., self.m.row)
            };
            crate::input::marks::report(crate::input::marks::Marks {
                anchor: at(primary.anchor),
                head: at(primary.head),
                clip: v,
                editable: !self.read_only,
            });
        }
        let (mut line, mut sub) = self.wrap_map.line_at_row(first_row);
        let mut tokens = Vec::new();
        let mut tokens_for = usize::MAX;
        let mut widest = self.max_cols.get();
        for row in first_row..last_row {
            if line >= doc.line_count() {
                break;
            }
            let text = doc.line(line);
            let y = v.y + row as f32 * self.m.row - oy;
            let span = self.wrap_map.row_span(doc, line, sub);
            let row_col = self.wrap_map.row_start_col(line, sub);
            let cells = visible_cells(ox, v.width, self.m.cw);
            let (vis, vis_col) = visible(text, span.clone(), row_col, tab, cells);
            // Walks forward from the last position asked for, inside `vis` only.
            let walked = Cell::new((vis.start, vis_col));
            let x_of = |b: usize| {
                let b = b.clamp(vis.start, vis.end);
                let (mut at, mut col) = walked.get();
                if b < at {
                    (at, col) = (vis.start, vis_col);
                }
                col = cols_after(&text[at..b], col, tab);
                walked.set((b, col));
                self.text_x - ox + (col - row_col) as f32 * self.m.cw
            };
            let mixed = self.mixed_row(line, sub);
            // Left edge and width of what is between two bytes.
            let spans = |a: usize, b: usize| match &mixed {
                Some(row) => {
                    let spans = row.spans(a..b).into_iter();
                    spans.map(|(x, w)| (self.text_x - ox + x, w)).collect()
                }
                None => vec![(x_of(a), x_of(b) - x_of(a))],
            };
            let line_start = doc.line_start(line);
            let abs = span.start + line_start..span.end + line_start;
            let shown = vis.start + line_start..vis.end + line_start;
            let is_caret_line = line == caret_line && sels.iter().all(Selection::is_empty);
            let bg = if is_caret_line && focused { hot } else { base };
            if is_caret_line && focused {
                c.fill_rect(
                    Rect::new(v.x + self.gutter, y, v.width - self.gutter, self.m.row),
                    hot,
                );
            }
            if sub == 0 {
                let mut measured = self.measured.borrow_mut();
                if measured.0 != doc.revision() {
                    *measured = (doc.revision(), HashSet::new());
                }
                if measured.1.insert(line) {
                    widest = widest.max(line_cols(text, tab));
                }
                let folded = self.is_folded(line + 1);
                if self.numbers
                    && (folded || ((self.over_gutter || ctx.compact) && self.can_fold(line)))
                {
                    let side = t.spacing.s3;
                    let (icon, ink) = if folded {
                        (IconName::ChevronRight, p.text)
                    } else {
                        (IconName::ChevronDown, p.muted)
                    };
                    let at = Rect::new(
                        v.x + self.gutter - t.spacing.s1 - side,
                        y + (self.m.row - side) * 0.5,
                        side,
                        side,
                    );
                    draw_icon(c, at, icon, t.focus_width * 0.6, ink);
                }
                if self.numbers {
                    let n = (line + 1).to_string();
                    mono(|| {
                        let w = font::measure_text(&n, small, FontWeight::Regular).width;
                        let ink = if line == caret_line { p.text } else { p.muted };
                        c.draw_text(
                            &n,
                            Point::new(
                                v.x + self.gutter - t.spacing.s3 - t.spacing.s2 - w,
                                y + (self.m.row - self.m.text_h) * 0.5,
                            ),
                            small,
                            FontWeight::Regular,
                            ink,
                        );
                    });
                }
            }
            let band = Rect::new(
                self.text_x - t.spacing.s2,
                y,
                self.text_w + t.spacing.s2,
                self.m.row,
            );
            c.push_clip(Rect::new(
                band.x,
                band.y,
                band.width.min(v.right() - band.x),
                band.height,
            ));
            // Find matches.
            let ms = self.finder.matches();
            let from = ms.partition_point(|m| m.end <= shown.start);
            for m in ms[from..].iter().take_while(|m| m.start < shown.end) {
                let (a, b) = (
                    m.start.max(abs.start) - line_start,
                    m.end.min(abs.end) - line_start,
                );
                let cur = current_find.as_ref() == Some(m);
                for (x, w) in spans(a, b) {
                    let rect = Rect::new(x, y, w, self.m.row);
                    c.fill_rect(rect, base.mix(p.warning, if cur { 0.5 } else { 0.28 }));
                    if cur {
                        c.stroke_rounded_rect(
                            rect,
                            CornerRadii::all(0.),
                            t.focus_width * 0.5,
                            p.warning,
                        );
                    }
                }
            }
            // Selections.
            for s in sels {
                let r = s.range();
                if s.is_empty() || r.end <= abs.start || r.start > abs.end {
                    continue;
                }
                let (a, b) = (
                    r.start.max(abs.start) - line_start,
                    r.end.min(abs.end) - line_start,
                );
                let past_end = r.end > abs.end && sub + 1 == self.wrap_map.rows_in(line);
                let more = if past_end { self.m.cw * 0.5 } else { 0. };
                if let Some(row) = &mixed {
                    for (x, w) in spans(a, b) {
                        c.fill_rect(Rect::new(x, y, w, self.m.row), p.accent_soft);
                    }
                    let end = self.text_x - ox + row.width();
                    c.fill_rect(Rect::new(end, y, more, self.m.row), p.accent_soft);
                } else {
                    let w = x_of(b) - x_of(a) + more;
                    c.fill_rect(Rect::new(x_of(a), y, w.max(0.), self.m.row), p.accent_soft);
                }
            }
            if let Some((a, b)) = bracket {
                for o in [a, b] {
                    if shown.contains(&o) {
                        let at = o - line_start;
                        let place = match &mixed {
                            Some(_) => spans(at, at + 1).first().copied(),
                            None => Some((x_of(at), self.m.cw)),
                        };
                        let (x, w) = place.unwrap_or_default();
                        c.stroke_rounded_rect(
                            Rect::new(x, y, w, self.m.row),
                            CornerRadii::all(0.),
                            t.focus_width * 0.5,
                            p.border_strong,
                        );
                    }
                }
            }
            if tokens_for != line {
                tokens = self.hl.borrow_mut().tokens(&Lines(&self.model), line);
                tokens_for = line;
            }
            let cache_ref = if bg == hot {
                &mut hot_cache
            } else {
                &mut cache
            };
            paint_runs(
                c,
                ctx,
                &self.m,
                text,
                mixed.as_ref().map_or(vis.clone(), |_| span.clone()),
                vis_col,
                &tokens,
                if mixed.is_some() {
                    self.text_x - ox
                } else {
                    x_of(vis.start)
                },
                y,
                tab,
                bg,
                cache_ref,
                mixed.as_ref(),
            );
            let caret_x = |byte: usize| match &mixed {
                Some(row) => {
                    let side = self.side_of(line_start + byte);
                    self.text_x - ox + row.caret(byte, side)
                }
                None => x_of(byte),
            };
            if sub + 1 == self.wrap_map.rows_in(line) && self.is_folded(line + 1) {
                let mark = self.rest_mark(line);
                let mark_fill = p.surface_sunken.mix(p.text, 0.12);
                let shape = mark.inset(crate::Insets::all(t.spacing.s0_5));
                c.fill_rounded_rect(shape, CornerRadii::all(t.radii.sm), mark_fill);
                for i in -1..=1 {
                    let x = shape.center().x + i as f32 * self.m.cw * 0.6;
                    let dot = (self.m.cw * 0.16).max(1.);
                    c.fill_circle(Point::new(x, shape.center().y), dot, p.muted);
                }
            }
            // Carets.
            if self.caret_visible(ctx) {
                for s in sels {
                    let h = s.head;
                    if h >= shown.start
                        && h <= shown.end
                        && (h < abs.end || (h == abs.end && sub + 1 == self.wrap_map.rows_in(line)))
                    {
                        let x = caret_x(h - line_start);
                        c.fill_rect(
                            Rect::new(x, y, (t.focus_width * 0.75).max(1.), self.m.row),
                            p.text,
                        );
                    }
                }
            }
            // The composed text stands in the line, and what follows moves along.
            if let Some((pre, caret)) = &self.preedit {
                let r = primary.range();
                if r.start >= shown.start && r.start <= shown.end {
                    let x = caret_x(r.start - line_start);
                    let rest = r.end.min(shown.end) - line_start;
                    let w = self.composed_width(pre);
                    c.fill_rect(Rect::new(x, y, band.right() - x, self.m.row), bg);
                    paint_runs(
                        c,
                        ctx,
                        &self.m,
                        text,
                        rest..vis.end,
                        cols_after(&text[vis.start..rest], vis_col, tab),
                        &tokens,
                        x + w,
                        y,
                        tab,
                        bg,
                        cache_ref,
                        None,
                    );
                    mono(|| {
                        c.draw_text(
                            pre,
                            Point::new(x, y + (self.m.row - self.m.text_h) * 0.5),
                            self.m.size,
                            FontWeight::Regular,
                            p.text,
                        )
                    });
                    c.fill_rect(Rect::new(x, y + self.m.row - 1.5, w, 1.5), p.text);
                    if self.caret_visible(ctx) {
                        let x = x + self.composed_width(&pre[..*caret]);
                        c.fill_rect(
                            Rect::new(x, y, (t.focus_width * 0.75).max(1.), self.m.row),
                            p.text,
                        );
                    }
                }
            }
            c.pop_clip();
            sub += 1;
            if sub >= self.wrap_map.rows_in(line) {
                sub = 0;
                line = match self.wrap_map.hidden_at(line + 1) {
                    Some(hidden) => hidden.end,
                    None => line + 1,
                };
            }
        }
        self.max_cols.set(widest);
        c.pop_clip();
        self.pane.paint(c, ctx);
        if self.bar.open {
            self.paint_bar(c, ctx);
        }
        c.stroke_rounded_rect(
            self.bounds,
            CornerRadii::all(0.),
            t.focus_width * 0.5,
            p.border,
        );
        c.pop_clip();
        if ctx.is_focus_visible(self.id) && self.bar.focus == FindFocus::None {
            focus(c, self.bounds, CornerRadii::all(t.radii.sm), t);
        }
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        let focused = ctx.is_focused(self.id);
        let edited = focused
            .then(|| text_edit::receive(self.id, e, |edit| self.accessible_edit(edit)))
            .flatten();
        let mut resp = match edited {
            Some(true) => {
                self.bar.focus = FindFocus::None;
                repaint
            }
            Some(false) => EventResponse::IGNORED,
            None => self.dispatch(e, ctx, focused),
        };
        self.update_tick(&UiContext {
            focused: if resp.release_focus {
                None
            } else {
                ctx.focused
            },
            ..*ctx
        });
        if self.reveal && !matches!(e, Event::Tick { .. }) {
            self.reveal_caret();
        }
        resp.request_tick |= self.ticking;
        if resp.handled {
            resp.needs_repaint = true;
        }
        resp
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !ctx.is_focused(self.id) {
            return None;
        }
        // The host focuses this editor as a unit. Route the IME to the same
        // child as keyboard input so each field owns its document and session.
        let field: &dyn Widget = match self.bar.focus {
            FindFocus::Query => &self.bar.query,
            FindFocus::Replace => &self.bar.with,
            FindFocus::None if self.read_only => {
                crate::input::note_editor(self.id);
                return None;
            }
            FindFocus::None => {
                let primary = self.model.primary();
                let p = match &self.preedit {
                    Some((pre, caret)) => {
                        let p = self.point_of(primary.range().start)?;
                        let x = p.x + self.composed_width(&pre[..*caret]);
                        Point::new(x.min(self.pane.viewport.right()), p.y)
                    }
                    None => self.point_of(primary.head)?,
                };
                crate::input::set_editor_document(self.id, self.text(), primary.range());
                crate::input::set_ime_kind(crate::input::TextKind::Code);
                return Some(Rect::new(p.x, p.y, ctx.theme.border_width(), self.m.row));
            }
        };
        field.ime_cursor_rect(&UiContext {
            focused: Some(field.id()),
            ..*ctx
        })
    }

    /// Only edge scrolling needs every frame. The caret asks through its responses, like the
    /// other text widgets, so a resting editor does not hold the window at the display rate.
    fn wants_tick(&self) -> bool {
        self.auto.is_some()
    }
}

impl CodeEditor {
    fn paint_bar(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let b = &self.bar;
        c.fill_rect(b.rect, p.surface);
        c.fill_rect(
            Rect::new(
                b.rect.x,
                b.rect.bottom() - t.focus_width * 0.5,
                b.rect.width,
                t.focus_width * 0.5,
            ),
            p.border,
        );
        let child = |id: WidgetId, active: bool| UiContext {
            focused: (ctx.is_focused(self.id) && active).then_some(id),
            ..*ctx
        };
        let ro = self.read_only;
        if !ro {
            b.toggle.paint(c, &child(b.toggle.id(), false));
        }
        b.query
            .paint(c, &child(b.query.id(), b.focus == FindFocus::Query));
        let n = self.finder.matches().len();
        let label = if b.query.value().is_empty() {
            String::new()
        } else if n == 0 {
            "No results".to_owned()
        } else {
            let plus = if self.finder.truncated() { "+" } else { "" };
            format!(
                "{} of {n}{plus}",
                self.finder.current().map_or(0, |i| i + 1)
            )
        };
        let size = copy_size(ctx);
        let h = font::measure_text(&label, size, FontWeight::Regular).height;
        c.push_clip(b.count);
        c.draw_text(
            &label,
            Point::new(b.count.x, b.count.center().y - h * 0.5),
            size,
            FontWeight::Regular,
            p.muted,
        );
        c.pop_clip();
        for w in [&b.case, &b.word] {
            w.paint(c, &child(w.id(), false));
        }
        for w in [&b.prev, &b.next, &b.close] {
            w.paint(c, &child(w.id(), false));
        }
        if b.replace && !ro {
            b.with
                .paint(c, &child(b.with.id(), b.focus == FindFocus::Replace));
            b.replace_one.paint(c, &child(b.replace_one.id(), false));
            b.replace_all.paint(c, &child(b.replace_all.id(), false));
        }
    }

    /// Routes an event to the find bar's controls. `Some` when it was theirs.
    fn bar_event(
        &mut self,
        e: &Event,
        ctx: &UiContext<'_>,
        focused: bool,
    ) -> Option<EventResponse> {
        if !self.bar.open {
            return None;
        }
        let pointer = e.pointer_position();
        let in_bar = pointer.is_some_and(|p| self.bar.rect.contains_half_open(p));
        // What begins on the code, a selection or a scroll bar, ends there too.
        let theirs = match e {
            Event::PointerDown { .. } => {
                self.pressed_code = !in_bar;
                false
            }
            Event::PointerMove(_) => self.pressed_code,
            Event::PointerUp { .. } => std::mem::take(&mut self.pressed_code),
            _ => false,
        };
        if theirs {
            return None;
        }
        let keyboard = focused
            && self.bar.focus != FindFocus::None
            && matches!(
                e,
                Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_) | Event::Ime(_)
            );
        if matches!(e, Event::PointerMove(_) | Event::PointerUp { .. }) && !in_bar {
            // Hover exits and releases still reach the controls.
            let _ = self.forward(e, ctx, focused);
            return None;
        }
        if !in_bar && !keyboard {
            return None;
        }
        if let Event::KeyDown { key, modifiers, .. } = e {
            if keyboard {
                match key {
                    Key::Escape => {
                        self.close_find();
                        return Some(EventResponse {
                            handled: true,
                            needs_repaint: true,
                            ..EventResponse::IGNORED
                        });
                    }
                    Key::Enter => {
                        if self.bar.focus == FindFocus::Replace {
                            self.replace_current();
                        } else {
                            self.sync_find(false);
                            self.find_step(!modifiers.shift);
                        }
                        return Some(EventResponse::HANDLED_REPAINT);
                    }
                    Key::Tab => {
                        self.bar.focus = match (self.bar.focus, self.bar.replace && !self.read_only)
                        {
                            (FindFocus::Query, true) => FindFocus::Replace,
                            (FindFocus::Replace, _) => FindFocus::Query,
                            (f, _) => f,
                        };
                        return Some(EventResponse::HANDLED_REPAINT);
                    }
                    Key::Character(ch)
                        if modifiers.alt
                            && !modifiers.ctrl
                            && matches!(ch.to_ascii_lowercase(), 'c' | 'ç') =>
                    {
                        self.toggle_option(true);
                        return Some(EventResponse::HANDLED_REPAINT);
                    }
                    Key::Character(ch)
                        if modifiers.alt
                            && !modifiers.ctrl
                            && matches!(ch.to_ascii_lowercase(), 'w' | '∑') =>
                    {
                        self.toggle_option(false);
                        return Some(EventResponse::HANDLED_REPAINT);
                    }
                    Key::Character(ch)
                        if modifiers.primary()
                            && is_shortcut(*modifiers)
                            && matches!(ch.to_ascii_lowercase(), 'f'..='h') =>
                    {
                        return None;
                    }
                    _ => {}
                }
            }
        }
        if let (Event::PointerDown { pos, .. }, true) = (e, in_bar) {
            if self.bar.query_rect.contains_half_open(*pos) {
                self.bar.focus = FindFocus::Query;
            } else if self.bar.replace && self.bar.with_rect.contains_half_open(*pos) {
                self.bar.focus = FindFocus::Replace;
            }
        }
        let before = self.bar.query.value().to_owned();
        let resp = self.forward(e, ctx, focused);
        if self.bar.query.take_changed() || before != self.bar.query.value() {
            self.sync_find(true);
        }
        self.bar_actions();
        Some(EventResponse {
            needs_repaint: true,
            request_focus: in_bar && matches!(e, Event::PointerDown { .. }),
            ..resp.in_popup(e)
        })
    }

    fn bar_actions(&mut self) {
        if self.bar.toggle.was_clicked() && !self.read_only {
            self.bar.replace = !self.bar.replace;
            if !self.bar.replace && self.bar.focus == FindFocus::Replace {
                self.bar.focus = FindFocus::Query;
            }
        }
        if self.bar.case.was_clicked() {
            self.toggle_option(true);
        }
        if self.bar.word.was_clicked() {
            self.toggle_option(false);
        }
        if self.bar.prev.was_clicked() {
            self.find_step(false);
        }
        if self.bar.next.was_clicked() {
            self.find_step(true);
        }
        if self.bar.close.was_clicked() {
            self.close_find();
        }
        if self.bar.replace_one.was_clicked() {
            self.replace_current();
        }
        if self.bar.replace_all.was_clicked() {
            self.replace_all();
        }
    }

    fn forward(&mut self, e: &Event, ctx: &UiContext<'_>, focused: bool) -> EventResponse {
        let b = &mut self.bar;
        let child = |id: WidgetId, active: bool| UiContext {
            focused: (focused && active).then_some(id),
            ..*ctx
        };
        let mut resp = EventResponse::IGNORED;
        let mut merge = |r: EventResponse| {
            resp.handled |= r.handled;
            resp.needs_repaint |= r.needs_repaint;
            resp.cursor = resp.cursor.or(r.cursor);
        };
        let f = b.focus;
        merge(
            b.query
                .handle_event(e, &child(b.query.id(), f == FindFocus::Query)),
        );
        if b.replace && !self.read_only {
            merge(
                b.with
                    .handle_event(e, &child(b.with.id(), f == FindFocus::Replace)),
            );
            merge(
                b.replace_one
                    .handle_event(e, &child(b.replace_one.id(), false)),
            );
            merge(
                b.replace_all
                    .handle_event(e, &child(b.replace_all.id(), false)),
            );
        }
        if !self.read_only {
            merge(b.toggle.handle_event(e, &child(b.toggle.id(), false)));
        }
        for w in [&mut b.case, &mut b.word] {
            let id = w.id();
            merge(w.handle_event(e, &child(id, false)));
        }
        for w in [&mut b.prev, &mut b.next, &mut b.close] {
            let id = w.id();
            merge(w.handle_event(e, &child(id, false)));
        }
        resp
    }

    fn dispatch(&mut self, e: &Event, ctx: &UiContext<'_>, focused: bool) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        if let Some(r) = self.bar_event(e, ctx, focused) {
            return r;
        }
        if let Some(response) = self.pane.handle(
            e,
            ScrollAxes {
                horizontal: !self.wrap,
                vertical: true,
            },
            ctx,
        ) {
            let Some(tap) = self.pane.take_tap() else {
                return response;
            };
            self.pane.replaying(true);
            let response = tap.replay(|e| self.dispatch(e, ctx, focused));
            self.pane.replaying(false);
            return response;
        }
        let v = self.pane.viewport;
        match e {
            Event::PointerMove(pos) => {
                self.last_pointer = *pos;
                if self.dragging {
                    if !self.still.moved(*pos) {
                        return repaint;
                    }
                    let outside = if pos.y < v.y {
                        pos.y - v.y
                    } else if pos.y >= v.bottom() {
                        pos.y - v.bottom()
                    } else {
                        0.
                    };
                    self.auto = (outside != 0.).then_some(outside);
                    let o = self.hit(Point::new(
                        pos.x,
                        pos.y.clamp(v.y, (v.bottom() - 1.).max(v.y)),
                    ));
                    self.drag_to(o);
                    return EventResponse {
                        request_tick: self.auto.is_some(),
                        cursor: Some(CursorIcon::Text),
                        ..repaint
                    };
                }
                let inside = v.contains_half_open(*pos) && !self.pane.on_bar(*pos, ctx);
                let over_gutter = inside && self.numbers && pos.x < v.x + self.gutter;
                let changed = self.over_gutter != over_gutter;
                self.over_gutter = over_gutter;
                let cursor = if inside && self.fold_pressed(*pos, ctx).is_some() {
                    Some(CursorIcon::Pointer)
                } else {
                    (inside && pos.x >= v.x + self.gutter).then_some(CursorIcon::Text)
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
            } if v.contains_half_open(*pos) => {
                // The click chooses a new caret, so a later cancel must not move it back.
                self.settle_composition();
                self.bar.focus = FindFocus::None;
                self.blink.restart();
                if let Some(line) = self.fold_pressed(*pos, ctx) {
                    self.toggle_fold(line + 1);
                    return EventResponse {
                        // Folding on a phone must not bring up its keyboard.
                        request_focus: !ctx.compact,
                        ..repaint
                    };
                }
                let o = self.hit(*pos);
                if pos.x < v.x + self.gutter && self.numbers {
                    self.model.select_line_at(o);
                    self.origin = Some(self.model.primary().range());
                } else if modifiers.alt {
                    self.model.add_caret(o);
                    self.origin = None;
                } else {
                    self.model.place(o, modifiers.shift);
                    self.origin = if modifiers.shift { None } else { Some(o..o) };
                }
                self.dragging = true;
                self.still = StillPress::at(*pos);
                self.reveal = true;
                EventResponse {
                    request_focus: true,
                    ..repaint
                }
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count,
                modifiers,
            } if v.contains_half_open(*pos) && pos.x >= v.x + self.gutter => {
                let o = self.hit(*pos);
                if *count >= 3 {
                    self.model.select_line_at(o);
                } else {
                    self.model.select_word_at(o, modifiers.alt);
                }
                self.origin = Some(self.model.primary().range());
                repaint
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Middle,
                ..
            } if v.contains_half_open(*pos) && !self.read_only => {
                let Some(text) = self.clipboard.borrow_mut().read_selection() else {
                    return EventResponse::IGNORED;
                };
                let at = self.hit(*pos);
                self.model.place(at, false);
                self.paste(&text);
                EventResponse {
                    request_focus: true,
                    ..repaint
                }
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.dragging => {
                if !self.model.primary().range().is_empty() {
                    if let Some(text) = self.model.copy_text() {
                        self.clipboard.borrow_mut().offer_selection(&text);
                    }
                }
                self.dragging = false;
                self.auto = None;
                self.origin = None;
                repaint
            }
            Event::Tick { dt_ms } => {
                let mut resp = EventResponse::IGNORED;
                if self.dragging {
                    if let Some(d) = self.auto {
                        let o = self.pane.offset();
                        self.pane
                            .set_offset(o.x, o.y + d.signum() * (d.abs() * 0.5 + 4.));
                        let pos = self.last_pointer;
                        let o = self.hit(Point::new(
                            pos.x,
                            pos.y.clamp(v.y, (v.bottom() - 1.).max(v.y)),
                        ));
                        self.drag_to(o);
                        resp = repaint;
                    }
                }
                if self.needs_blink(ctx) {
                    resp.needs_repaint |= self.blink.advance(*dt_ms);
                }
                resp
            }
            Event::FocusGained => {
                self.blink.restart();
                repaint
            }
            Event::FocusLost => {
                self.dragging = false;
                self.pressed_code = false;
                self.auto = None;
                self.settle_composition();
                if self.bar.open {
                    // A find field keeps what is composed in it too.
                    let _ = self.forward(e, ctx, false);
                }
                repaint
            }
            Event::KeyDown { key: Key::Tab, .. } if !focused => EventResponse {
                request_focus: true,
                ..repaint
            },
            Event::KeyDown { key, modifiers, .. } if focused => {
                self.blink.restart();
                // Whoever has no mouse gets out with Escape, then Tab.
                let leaves = self.leaving && *key == Key::Tab;
                self.leaving = false;
                if leaves {
                    return EventResponse::IGNORED;
                }
                if self.key(*key, *modifiers) {
                    repaint
                } else {
                    EventResponse::IGNORED
                }
            }
            Event::TextInput(s) if focused && !self.read_only => {
                self.edit(|m| m.insert(s));
                repaint
            }
            Event::Ime(ime) if focused => {
                match ime {
                    ImeEvent::Preedit {
                        text,
                        selection,
                        replacement,
                    } => self.compose(text, selection.as_ref(), replacement.as_ref()),
                    ImeEvent::Commit { text, replacement } => {
                        self.preedit = None;
                        self.preedit_prior = None;
                        self.edit(|m| {
                            if let Some(r) = replacement {
                                // macOS press-and-hold swaps the letter just typed.
                                m.select(r.start..r.end.max(r.start));
                            }
                            m.insert_literal(text, false)
                        });
                    }
                    ImeEvent::Cancel | ImeEvent::End | ImeEvent::Start => {
                        self.end_composition();
                    }
                }
                repaint
            }
            _ => EventResponse::IGNORED,
        }
    }

    fn key(&mut self, key: Key, m: Modifiers) -> bool {
        let (key, m) = super::text_editor::older_key(key, m, crate::input::Os::current());
        let page = ((self.pane.viewport.height / self.m.row) as isize).max(1);
        let ext = m.shift;
        // The option key of a Mac turns brackets into quotation marks.
        if m.primary() && (m.alt || m.shift) {
            if let Key::Character(c @ ('[' | '{' | '\u{201c}' | ']' | '}' | '\u{2018}')) = key {
                self.fold_at_caret(matches!(c, '[' | '{' | '\u{201c}'));
                return true;
            }
        }
        if m.primary() {
            if let (Key::Character(ch), true) = (key, is_shortcut(m)) {
                let c = ch.to_ascii_lowercase();
                match c {
                    'a' => self.model.select_all(),
                    'c' | 'x' if c == 'c' || !self.read_only => {
                        if let Some(t) = self.model.copy_text() {
                            let copied = self.clipboard.borrow_mut().write_text(&t).is_ok();
                            if copied && c == 'x' {
                                self.model.remove_copied_text();
                                self.after_edit(true);
                            }
                        }
                    }
                    'v' if !self.read_only => {
                        let text = self.clipboard.borrow_mut().read_text();
                        if let Ok(Some(t)) = text {
                            self.paste(&t);
                        }
                    }
                    'z' | 'y' if !self.read_only => {
                        if m.shift || c == 'y' {
                            self.model.redo()
                        } else {
                            self.model.undo()
                        };
                        self.after_edit(true);
                    }
                    'f' => self.open_find(false),
                    'h' => self.open_find(true),
                    'g' => {
                        if self.finder.query().is_empty() {
                            self.open_find(false);
                        } else {
                            self.find_step(!m.shift);
                        }
                    }
                    'd' => {
                        if let Some(r) = self.model.select_next_occurrence() {
                            self.reveal = true;
                            let _ = r;
                        }
                    }
                    'l' if m.shift => {
                        self.model.select_all_occurrences();
                    }
                    '/' if !self.read_only => {
                        self.model.toggle_comment();
                        self.after_edit(true);
                    }
                    ']' if !self.read_only => {
                        self.model.indent();
                        self.after_edit(true);
                    }
                    '[' if !self.read_only => {
                        self.model.outdent();
                        self.after_edit(true);
                    }
                    _ => return false,
                }
                self.reveal = true;
                return true;
            }
            if m.alt && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                let d = if key == Key::ArrowUp { -1 } else { 1 };
                self.model.add_cursors_vertical(d, &self.wrap_map);
                self.reveal = true;
                return true;
            }
        }
        match key {
            Key::ArrowLeft if m.meta => self.model.move_by(Movement::LineStart, ext),
            Key::ArrowRight if m.meta => self.model.move_by(Movement::LineEnd, ext),
            Key::ArrowLeft if word_mod(m) => self.model.move_by(Movement::WordLeft, ext),
            Key::ArrowRight if word_mod(m) => self.model.move_by(Movement::WordRight, ext),
            Key::ArrowLeft | Key::ArrowRight if self.step_mixed(key == Key::ArrowRight, ext) => {}
            Key::ArrowLeft => self.model.move_by(Movement::Left, ext),
            Key::ArrowRight => self.model.move_by(Movement::Right, ext),
            Key::ArrowUp if m.meta => self.model.move_by(Movement::DocStart, ext),
            Key::ArrowDown if m.meta => self.model.move_by(Movement::DocEnd, ext),
            Key::ArrowUp => self.model.move_vertical(-1, ext, &self.wrap_map),
            Key::ArrowDown => self.model.move_vertical(1, ext, &self.wrap_map),
            Key::PageUp | Key::Character('\u{f72c}') => {
                self.model.move_vertical(-page, ext, &self.wrap_map)
            }
            Key::PageDown | Key::Character('\u{f72d}') => {
                self.model.move_vertical(page, ext, &self.wrap_map)
            }
            Key::Home if m.primary() => self.model.move_by(Movement::DocStart, ext),
            Key::End if m.primary() => self.model.move_by(Movement::DocEnd, ext),
            Key::Home => self.model.move_by(Movement::LineStart, ext),
            Key::End => self.model.move_by(Movement::LineEnd, ext),
            Key::Escape => {
                if self.model.selections().len() > 1 || !self.model.primary().is_empty() {
                    let p = self.model.primary();
                    self.model.set_selections(vec![Selection::caret(p.head)]);
                } else {
                    self.leaving = true;
                    return false;
                }
            }
            _ if self.read_only => return false,
            Key::Enter => {
                self.model.newline();
                self.after_edit(true);
            }
            Key::Tab if m.shift => {
                self.model.outdent();
                self.after_edit(true);
            }
            Key::Tab => {
                self.model.indent();
                self.after_edit(true);
            }
            Key::Backspace if m.meta => {
                self.model.delete_to_line_start();
                self.after_edit(true);
            }
            Key::Delete if m.meta => {
                self.model.delete_to_line_end();
                self.after_edit(true);
            }
            Key::Backspace if word_mod(m) => {
                self.model.delete_word_backward();
                self.after_edit(true);
            }
            Key::Delete if word_mod(m) => {
                self.model.delete_word_forward();
                self.after_edit(true);
            }
            Key::Backspace => {
                self.model.backspace();
                self.after_edit(true);
            }
            Key::Delete => {
                self.model.delete_forward();
                self.after_edit(true);
            }
            _ => return false,
        }
        self.reveal = true;
        true
    }
}
