//! A scrollable reader for Markdown documents.
use super::{
    IconName,
    card::{focus, full, ink},
    code_block::CodeBlock,
    copy_size, draw_icon,
};
use crate::{
    AccessAction, AccessRole, Canvas, ClipPolicy, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole,
    clipboard::Clipboard,
    font,
    input::{CursorIcon, StillPress},
    markdown::{Alignment, Block, Document, Inline, Language, ListItem, parse},
    overlay::scrolled_height,
    text::{Direction, WrapMode, bidi, layout::StyleRun},
    untrusted::is_safe_link,
};
use std::{cell::RefCell, ops::Range, rc::Rc};

mod select;

#[derive(Clone, Copy, Default)]
struct Style {
    weight: FontWeight,
    code: bool,
    italic: bool,
    strike: bool,
    link: Option<usize>,
}

struct Fragment {
    rect: Rect,
    text: String,
    size: f32,
    style: Style,
    inset: f32,
    /// Its part of the text of the page. Empty for the mark of a list.
    bytes: Range<usize>,
}

#[derive(PartialEq)]
enum Action {
    Link(String),
    Task(usize),
    Copy(usize),
}

/// What a page was set for, so that scrolling only moves it.
struct Setting {
    theme: Theme,
    width: f32,
    compact: bool,
    scale: f32,
    fonts: u64,
    /// Where the first block was placed.
    origin: Point,
    /// Height of the whole document.
    height: f32,
    /// How many of the first blocks still stand as they were set.
    stands: usize,
    /// Whether that is the whole document.
    whole: bool,
    /// What the page had before each block, and at its end.
    marks: Vec<Mark>,
}

/// How far a page was set.
#[derive(Clone, Copy)]
struct Mark {
    /// Below the first block.
    y: f32,
    text: usize,
    code: usize,
    fills: usize,
    fragments: usize,
    actions: usize,
    hits: usize,
    tasks: usize,
}

impl Setting {
    fn matches(&self, width: f32, ctx: &UiContext<'_>, fonts: u64) -> bool {
        self.width == width
            && self.compact == ctx.compact
            && self.scale == ctx.scale_factor
            && self.fonts == fonts
            && self.theme == *ctx.theme
    }
}

#[derive(Default)]
struct Page {
    /// Everything there is to read, as it is copied.
    text: String,
    /// The part of `text` each block of code has.
    code: Vec<Range<usize>>,
    fills: Vec<(Rect, Color)>,
    fragments: Vec<Fragment>,
    actions: Vec<Action>,
    /// What each action is called: the words of the link, those beside the box of a task.
    names: Vec<String>,
    hits: Vec<(Rect, usize)>,
    /// Middle of the first line set since this was last cleared, where a list marker goes.
    first_line: Option<f32>,
    /// Whether the list, quote or table being set runs from right to left.
    rtl: bool,
}

/// Height of one line of text, including the space between lines.
fn line_row(size: f32, ctx: &UiContext<'_>) -> f32 {
    font::line_height(size) + ctx.theme.spacing.s1
}

fn target(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.control_heights.touch
    } else {
        ctx.theme.control_heights.xs
    }
}

impl Page {
    /// Where the content ends that reaches furthest to the right.
    fn right(&self, code: &[Rect]) -> f32 {
        let fills = self.fills.iter().map(|(r, _)| r);
        let words = self.fragments.iter().map(|f| &f.rect);
        let hits = self.hits.iter().map(|(r, _)| r);
        let all = fills.chain(words).chain(hits).chain(code);
        all.map(|r| r.right()).fold(0., f32::max)
    }
    fn mark(&self, y: f32, tasks: usize) -> Mark {
        Mark {
            y,
            text: self.text.len(),
            code: self.code.len(),
            fills: self.fills.len(),
            fragments: self.fragments.len(),
            actions: self.actions.len(),
            hits: self.hits.len(),
            tasks,
        }
    }
    /// Takes away what was set after `mark`.
    fn return_to(&mut self, mark: &Mark) {
        self.text.truncate(mark.text);
        self.code.truncate(mark.code);
        self.fills.truncate(mark.fills);
        self.fragments.truncate(mark.fragments);
        self.actions.truncate(mark.actions);
        self.names.truncate(mark.actions);
        self.hits.truncate(mark.hits);
        self.first_line = None;
    }
    fn action(&mut self, a: Action) -> usize {
        self.actions.push(a);
        self.names.push(String::new());
        self.actions.len() - 1
    }
    /// Gives the words from `from` on to the task `action`, or without one each link its own.
    fn name(&mut self, from: usize, action: Option<usize>) {
        let mut last = None;
        for f in &self.fragments[from..] {
            let Some(of) = action.or(f.style.link) else {
                continue;
            };
            let said = &mut self.names[of];
            // A line that breaks between words has left out the space.
            if last.is_some_and(|last| last != f.rect.y) && !said.is_empty() && !said.ends_with(' ')
            {
                said.push(' ');
            }
            last = Some(f.rect.y);
            said.push_str(&f.text);
        }
    }
    fn collect<'a>(&mut self, parts: &'a [Inline], style: Style, runs: &mut Vec<(&'a str, Style)>) {
        for part in parts {
            let mut next = style;
            let inner = match part {
                Inline::Text(text) | Inline::Code(text) => {
                    next.code = matches!(part, Inline::Code(_));
                    if !text.is_empty() {
                        runs.push((text, next))
                    }
                    continue;
                }
                Inline::Bold(nodes) => {
                    next.weight = FontWeight::SemiBold;
                    nodes
                }
                Inline::Italic(nodes) => {
                    next.italic = true;
                    nodes
                }
                Inline::Strike(nodes) => {
                    next.strike = true;
                    nodes
                }
                Inline::Link { url, label } => {
                    if is_safe_link(url) && !label.is_empty() {
                        next.link = Some(self.action(Action::Link(url.clone())));
                    }
                    label
                }
            };
            self.collect(inner, next, runs);
        }
    }

    // Use the same shaped runs for word wrapping, link hit testing and painting.
    fn paragraph(
        &mut self,
        parts: &[Inline],
        area: Rect,
        size: f32,
        bold: bool,
        align: Alignment,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let mut runs = Vec::new();
        let weight = if bold {
            FontWeight::SemiBold
        } else {
            FontWeight::Regular
        };
        self.collect(
            parts,
            Style {
                weight,
                ..Style::default()
            },
            &mut runs,
        );
        let s = ctx.theme.spacing;
        let mut text = String::new();
        let mut styles = Vec::new();
        let plain_row = line_row(size, ctx);
        let min = target(ctx);
        for &(part, style) in &runs {
            let start = text.len();
            text.push_str(part);
            let mut padding = if style.code { s.s1 } else { 0. };
            if style.link.is_some() {
                let w = font::measure_text(part, size, style.weight).width;
                padding = padding.max((min - w) * 0.5);
            }
            styles.push(StyleRun {
                weight: style.weight,
                range: start..text.len(),
                padding,
                font: None,
            });
        }
        let from = self.text.len();
        self.text.push_str(&text);
        let layout = crate::text::with_shared_line_cache(|cache| {
            cache.styled(
                &text,
                size,
                weight,
                WrapMode::Word,
                Some(area.width),
                ctx.scale_factor,
                &styles,
            )
        });
        // Numbers alone keep the side of what they belong to.
        let align = match align {
            Alignment::Left if self.rtl && bidi::strong(&text).is_none() => Alignment::Right,
            _ => align,
        };
        let mut y = area.y;
        for (i, line) in layout.lines.iter().enumerate() {
            let rtl = layout.line_direction(i).is_rtl();
            // The white space that ends a line from right to left hangs over its left edge.
            let hang = if rtl { layout.line_x(i) } else { 0. };
            let wide = if rtl {
                line.bounds.right() - hang
            } else {
                line.bounds.width
            };
            let gap = (area.width - wide).max(0.);
            let left = area.x - hang
                + match align {
                    Alignment::Left if rtl => gap,
                    Alignment::Left => 0.,
                    Alignment::Center => gap * 0.5,
                    Alignment::Right => gap,
                };
            let mut shift = 0.;
            let mut last_hit = None::<f32>;
            let first = styles.partition_point(|run| run.range.end <= line.range.start);
            // Only a line that holds a link grows to the size of a target.
            let linked = (styles.iter().zip(&runs).skip(first))
                .take_while(|(run, _)| run.range.start < line.range.end)
                .any(|(_, (_, style))| style.link.is_some());
            let row = if linked {
                plain_row.max(min)
            } else {
                plain_row
            };
            self.first_line.get_or_insert(y + row * 0.5);
            let mut pieces = Vec::new();
            for (j, run) in styles.iter().enumerate().skip(first) {
                if run.range.start >= line.range.end {
                    break;
                }
                let of_run = layout.pieces(i, run.range.clone());
                pieces.extend(of_run.into_iter().map(|piece| (j, piece)));
            }
            // From left to right, whatever order they are read in.
            let mixed = layout.has_rtl();
            if mixed {
                pieces.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
            }
            for (j, piece) in pieces {
                let run = &styles[j];
                let style = runs[j].1;
                let (x, w) = (piece.x, piece.width);
                let mut start = left + x + shift;
                if let Some(action) = style.link {
                    // A soft wrap can leave just one glyph of a link on this line. Its target
                    // reaches over the text around it, never over another link.
                    let reach = w.max(min);
                    let fit = |start: f32| start.min(area.right() - reach).max(area.x);
                    let free = last_hit.map_or(area.x, |right| right + s.s2);
                    start = start.max(free);
                    if !mixed
                        && last_hit.is_some()
                        && (fit(start) < free || start + w > area.right() + 0.01)
                    {
                        y += row;
                        start = area.x;
                    }
                    let hit = Rect::new(fit(start), y, reach, row);
                    last_hit = Some(hit.right());
                    self.hits.push((hit, action));
                } else if !mixed && start + w > area.right() + 0.01 && shift > 0. {
                    y += row;
                    last_hit = None;
                    start = area.x;
                }
                let rect = Rect::new(start, y, w, row);
                shift = start - (left + x);
                self.fragments.push(Fragment {
                    rect,
                    size,
                    style,
                    inset: piece.inset(&run.range, run.padding),
                    bytes: from + piece.range.start..from + piece.range.end,
                    text: piece.text.into_owned(),
                });
            }
            y += row;
        }
        y - area.y
    }

    fn table(
        &mut self,
        headers: &[Vec<Inline>],
        alignments: &[Alignment],
        rows: &[Vec<Vec<Inline>>],
        area: Rect,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let mut y = area.y;
        let count = headers.len().max(1);
        let fit = (area.width / (target(ctx) + s.s4)).floor().max(1.) as usize;
        let cols = count.min(fit);
        let col = area.width / cols as f32;
        for (index, cells) in std::iter::once(headers)
            .chain(rows.iter().map(Vec::as_slice))
            .enumerate()
        {
            let top = y;
            self.between(if index > 0 { "\n" } else { "" });
            for (band, chunk) in cells.chunks(cols).enumerate() {
                let mut height = target(ctx);
                let mut set = Vec::with_capacity(chunk.len());
                for (i, cell) in chunk.iter().enumerate() {
                    self.between(if band * cols + i > 0 { "\t" } else { "" });
                    // The first column is where the table begins to be read.
                    let place = if self.rtl { cols - 1 - i } else { i };
                    let slot = Rect::new(area.x + place as f32 * col + s.s2, y, col - s.s4, 0.);
                    let align = alignments
                        .get(band * cols + i)
                        .copied()
                        .unwrap_or(Alignment::Left);
                    let from = (self.fragments.len(), self.hits.len());
                    let used = self.paragraph(cell, slot, copy_size(ctx), index == 0, align, ctx);
                    height = height.max(used + s.s2);
                    set.push((from, used));
                }
                // Every cell sits in the middle of its row.
                for (i, &((fragments, hits), used)) in set.iter().enumerate() {
                    let end = (set.get(i + 1))
                        .map_or((self.fragments.len(), self.hits.len()), |next| next.0);
                    let down = (height - used) * 0.5;
                    for fragment in &mut self.fragments[fragments..end.0] {
                        fragment.rect.y += down;
                    }
                    for (hit, _) in &mut self.hits[hits..end.1] {
                        hit.y += down;
                    }
                }
                y += height;
            }
            if index == 0 {
                self.fills.push((
                    Rect::new(area.x, top, area.width, y - top),
                    p.surface_raised,
                ))
            }
            self.fills.push((
                Rect::new(area.x, y, area.width, t.focus_width * 0.5),
                p.border,
            ));
        }
        y - area.y
    }
}

/// Markdown reader with tab traversal, inline actions and embedded code blocks.
/// Link activation reports a destination without launching an external browser.
pub struct MarkdownView {
    id: WidgetId,
    document: Document,
    bounds: Rect,
    page: Page,
    setting: Option<Setting>,
    /// Where each code block sits on the page.
    code_rects: Vec<Rect>,
    #[cfg(test)]
    /// How many blocks were set so far.
    typeset_count: usize,
    code: Vec<CodeBlock>,
    tasks: Vec<bool>,
    pub(super) fixed_tasks: bool,
    /// Whether it is as large as its text, and what it measured last.
    natural: bool,
    measured: RefCell<Option<(Setting, f32)>>,
    offset: f32,
    limit: f32,
    active: Option<usize>,
    /// The pointer, from the corner of the reader, so that a page that moves as a whole looks the
    /// same drawn anew or moved.
    pointer: Option<Point>,
    hover: Option<usize>,
    pressed: Option<usize>,
    activated: Option<String>,
    toggled: Option<(usize, bool)>,
    clipboard: Option<Rc<RefCell<dyn Clipboard>>>,
    /// What the person chose to copy, and whether the pointer still moves its end.
    chosen: Option<select::Chosen>,
    choosing: bool,
    still: StillPress,
}

/// The direction of the first letter in `block`. Code has none.
fn first_strong(block: &Block) -> Option<Direction> {
    fn of_inline(parts: &[Inline]) -> Option<Direction> {
        parts.iter().find_map(|part| match part {
            Inline::Text(text) => bidi::strong(text),
            Inline::Code(_) => None,
            Inline::Bold(inner) | Inline::Italic(inner) | Inline::Strike(inner) => of_inline(inner),
            Inline::Link { label, .. } => of_inline(label),
        })
    }
    match block {
        Block::Heading { content, .. } => of_inline(content),
        Block::Paragraph(parts) => of_inline(parts),
        Block::Quote(blocks) => blocks.iter().find_map(first_strong),
        Block::List { items, .. } => (items.iter())
            .flat_map(|item| &item.blocks)
            .find_map(first_strong),
        Block::Table { headers, rows, .. } => (headers.iter())
            .chain(rows.iter().flatten())
            .find_map(|cell| of_inline(cell)),
        Block::Rule | Block::Code { .. } => None,
    }
}

/// Tag and source of every code block, in document order.
fn code_sources(document: &Document) -> Vec<(&str, &str)> {
    fn gather<'a>(blocks: &'a [Block], out: &mut Vec<(&'a str, &'a str)>) {
        for block in blocks {
            match block {
                Block::Code { tag, code } => out.push((tag, code)),
                Block::Quote(blocks) => gather(blocks, out),
                Block::List { items, .. } => {
                    for item in items {
                        gather(&item.blocks, out)
                    }
                }
                _ => {}
            }
        }
    }
    let mut sources = Vec::new();
    gather(&document.blocks, &mut sources);
    sources
}

/// The written state of every task, in document order.
fn task_marks(document: &Document) -> Vec<bool> {
    fn gather(blocks: &[Block], marks: &mut Vec<bool>) {
        for block in blocks {
            match block {
                Block::Quote(blocks) => gather(blocks, marks),
                Block::List { items, .. } => {
                    for item in items {
                        marks.extend(item.checked);
                        gather(&item.blocks, marks);
                    }
                }
                _ => {}
            }
        }
    }
    let mut marks = Vec::new();
    gather(&document.blocks, &mut marks);
    marks
}

/// Sets blocks onto a page, walking nested ones in document order.
struct Setter<'a, 'c> {
    page: Page,
    code: &'a mut [CodeBlock],
    code_rects: Vec<Rect>,
    tasks: usize,
    /// How many lists this is in.
    lists: usize,
    ctx: &'a UiContext<'c>,
}

impl Setter<'_, '_> {
    /// The narrowest column worth indenting into. Deeper blocks stay at their parent's edge.
    fn narrowest(&self) -> f32 {
        self.ctx.theme.spacing.s8 * 4.
    }

    /// Sets `blocks` below each other, `gap` apart, and returns their height.
    fn blocks(&mut self, blocks: &[Block], x: f32, top: f32, w: f32, gap: f32) -> f32 {
        let mut y = top;
        for (i, block) in blocks.iter().enumerate() {
            if i > 0 {
                y += gap;
                self.page.between("\n\n");
            }
            y += self.block(block, x, y, w);
        }
        y - top
    }

    fn block(&mut self, block: &Block, x: f32, y: f32, w: f32) -> f32 {
        // Markers, bars and columns stand on the side the words inside begin.
        let outer = self.page.rtl;
        if let Block::List { .. } | Block::Quote(_) | Block::Table { .. } = block {
            self.page.rtl = first_strong(block).map_or(outer, Direction::is_rtl);
        }
        let height = self.set(block, x, y, w);
        self.page.rtl = outer;
        height
    }

    fn set(&mut self, block: &Block, x: f32, y: f32, w: f32) -> f32 {
        let ctx = self.ctx;
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let scale = t.type_scale;
        let area = Rect::new(x, y, w, 0.);
        let text = copy_size(ctx);
        match block {
            Block::Heading { level, content } => {
                let size = match level {
                    1 => scale.display,
                    2 => scale.heading,
                    3 | 4 => scale.copy_lg,
                    _ => scale.copy,
                };
                (self.page).paragraph(content, area, size, true, Alignment::Left, ctx)
            }
            Block::Paragraph(parts) => {
                (self.page).paragraph(parts, area, text, false, Alignment::Left, ctx)
            }
            Block::Quote(blocks) => {
                let side = if w - s.s8 < self.narrowest() {
                    0.
                } else {
                    s.s4
                };
                let fill = self.page.fills.len();
                let inner = self.blocks(blocks, x + side, y + s.s2, w - side * 2., s.s2);
                let h = inner.max(line_row(text, ctx)) + s.s4;
                if side > 0. {
                    let left = if self.page.rtl {
                        x + w - t.focus_width
                    } else {
                        x
                    };
                    let bar = Rect::new(left, y, t.focus_width, h);
                    let under = [(Rect::new(x, y, w, h), p.surface_sunken), (bar, p.muted)];
                    // Below whatever the quoted blocks fill.
                    self.page.fills.splice(fill..fill, under);
                }
                h
            }
            Block::Rule => {
                let h = t.focus_width * 0.5;
                self.page.fills.push((Rect::new(x, y, w, h), p.border));
                h
            }
            Block::List {
                start,
                tight,
                items,
            } => self.list(*start, *tight, items, area),
            Block::Table {
                headers,
                alignments,
                rows,
            } => self.page.table(headers, alignments, rows, area, ctx),
            Block::Code { .. } => {
                let index = self.code_rects.len();
                let Some(child) = self.code.get_mut(index) else {
                    return 0.;
                };
                let rect = Rect::new(x, y, w, child.height(ctx));
                // Laying it out places the Copy button.
                child.layout(rect, ctx);
                let copy = child.copy_bounds();
                self.page.first_line.get_or_insert(copy.center().y);
                self.code_rects.push(rect);
                let from = self.page.text.len();
                self.page.text.push_str(child.source());
                self.page.code.push(from..self.page.text.len());
                let action = self.page.action(Action::Copy(index));
                self.page.hits.push((copy, action));
                rect.height
            }
        }
    }

    fn list(&mut self, start: Option<usize>, tight: bool, items: &[ListItem], area: Rect) -> f32 {
        let ctx = self.ctx;
        let s = ctx.theme.spacing;
        let size = copy_size(ctx);
        let row = line_row(size, ctx);
        let min = target(ctx);
        let width = |text: &str| font::measure_text(text, size, FontWeight::Regular).width;
        let number = |n: usize, i: usize| format!("{}.", n.saturating_add(i));
        // One column for every marker, so the text of all items lines up.
        let mut column = ctx.theme.control_heights.xs;
        if let Some(n) = start {
            column = column
                .max(width(&number(n, 0)))
                .max(width(&number(n, items.len().saturating_sub(1))));
        }
        if items.iter().any(|item| item.checked.is_some()) {
            column = column.max(min);
        }
        let indent = column + s.s2;
        let rtl = self.page.rtl;
        let left = if rtl { area.x } else { area.x + indent };
        let slot = |y: f32| Rect::new(left, y, area.width - indent, 0.);
        let nests = area.width - indent >= self.narrowest();
        let (item_gap, block_gap) = match (tight, ctx.compact) {
            (true, false) => (s.s1, s.s1),
            (true, true) => (s.s2, s.s2),
            (false, _) => (s.s3, s.s2),
        };
        let mut y = area.y;
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                y += item_gap;
                self.page.between(if tight { "\n" } else { "\n\n" });
            }
            let sign = match (item.checked, start) {
                (Some(true), _) => "- [x] ".to_owned(),
                (Some(false), _) => "- [ ] ".to_owned(),
                (None, Some(n)) => number(n, i) + " ",
                (None, None) => "- ".to_owned(),
            };
            let depth = self.lists * 2;
            self.page.text.push_str(&" ".repeat(depth));
            self.page.text.push_str(&sign);
            self.lists += 1;
            let top = y;
            // A task is a target, so its first line sits in the middle of one.
            let mut hit = None;
            let from = self.page.fragments.len();
            if item.checked.is_some() {
                let action = self.page.action(Action::Task(self.tasks));
                self.tasks += 1;
                hit = Some(self.page.hits.len());
                self.page.hits.push((Rect::ZERO, action));
                y += ((min - row) * 0.5).max(0.);
            }
            let outer = self.page.first_line.take();
            for (j, block) in item.blocks.iter().enumerate() {
                if j > 0 {
                    y += block_gap;
                    self.page.between("\n");
                }
                let text = matches!(block, Block::Paragraph(_) | Block::Heading { .. });
                let at = if text || nests {
                    slot(y)
                } else {
                    if j == 0 {
                        // The marker gets a line of its own above a block at its own edge.
                        self.page.first_line = Some(y + row * 0.5);
                        y += row + block_gap;
                    }
                    Rect::new(area.x, y, area.width, 0.)
                };
                y += self.block(block, at.x, y, at.width);
            }
            self.lists -= 1;
            let middle = self.page.first_line.unwrap_or(y + row * 0.5);
            self.page.first_line = outer.or(Some(middle));
            y = y.max(middle + row * 0.5);
            if let Some(hit) = hit {
                let left = if rtl {
                    area.right() - column
                } else {
                    area.x + column - min
                };
                let rect = Rect::new(left, middle - min * 0.5, min, min);
                self.page.hits[hit].0 = rect;
                let action = self.page.hits[hit].1;
                self.page.name(from, Some(action));
                y = y.max(rect.bottom()).max(top + min);
            } else {
                let mut marker = start.map_or_else(|| "•".to_owned(), |n| number(n, i));
                let w = width(&marker);
                // Numbers line up on their last digit, bullets in the middle.
                let side = if start.is_some() { 1. } else { 0.5 };
                let x = if rtl {
                    // The dot of a number stands on its left here.
                    marker = bidi::on_side(&marker, Direction::RightToLeft);
                    area.right() - column + (column - w) * (1. - side)
                } else {
                    area.x + (column - w) * side
                };
                self.page.fragments.push(Fragment {
                    rect: Rect::new(x, middle - row * 0.5, w, row),
                    style: Style::default(),
                    text: marker,
                    size,
                    inset: 0.,
                    bytes: 0..0,
                });
            }
        }
        y - area.y
    }
}

impl MarkdownView {
    /// Parses a Markdown source string.
    pub fn new(source: impl AsRef<str>) -> Self {
        Self::from_document(parse(source.as_ref()))
    }
    /// Mounts a parsed document.
    pub fn from_document(document: Document) -> Self {
        let code = code_sources(&document)
            .into_iter()
            .map(|(tag, source)| CodeBlock::new(Language::from_tag(tag), source))
            .collect();
        let tasks = task_marks(&document);
        Self {
            id: WidgetId::next(),
            document,
            bounds: Rect::ZERO,
            page: Page::default(),
            setting: None,
            code_rects: Vec::new(),
            #[cfg(test)]
            typeset_count: 0,
            code,
            tasks,
            fixed_tasks: false,
            natural: false,
            measured: RefCell::new(None),
            offset: 0.,
            limit: 0.,
            active: None,
            pointer: None,
            hover: None,
            pressed: None,
            activated: None,
            toggled: None,
            clipboard: None,
            chosen: None,
            choosing: false,
            still: StillPress::default(),
        }
    }
    /// Swaps in a newer version of the document, keeping the reader's focus, press, scroll
    /// position, ticked tasks and unchanged code blocks. Recompose before the next paint.
    pub(crate) fn set_document(&mut self, document: Document) {
        let old = std::mem::replace(&mut self.document, document);
        self.measured.take();
        let mut previous = std::mem::take(&mut self.code)
            .into_iter()
            .zip(code_sources(&old));
        let clipboard = &self.clipboard;
        self.code = code_sources(&self.document)
            .into_iter()
            .map(|(tag, source)| match previous.next() {
                Some((block, same)) if same == (tag, source) => block,
                _ => {
                    let mut block = CodeBlock::new(Language::from_tag(tag), source);
                    if let Some(shared) = clipboard {
                        block.clipboard = shared.clone();
                    }
                    block
                }
            })
            .collect();
        let written = task_marks(&old);
        let mut tasks = task_marks(&self.document);
        for ((task, now), was) in tasks.iter_mut().zip(&self.tasks).zip(written) {
            if *now != was {
                *task = *now;
            }
        }
        self.tasks = tasks;
        // An answer that grows changes at its end.
        let blocks = old.blocks.iter().zip(&self.document.blocks);
        let same = blocks.take_while(|(old, new)| old == new).count();
        if let Some(setting) = &mut self.setting {
            setting.stands = setting.stands.min(same);
            setting.whole = false;
        }
    }
    /// The mounted document.
    #[cfg(test)]
    pub(crate) fn document(&self) -> &Document {
        &self.document
    }
    /// Shares a clipboard between all embedded Copy actions.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        let shared: Rc<RefCell<dyn Clipboard>> = Rc::new(RefCell::new(clipboard));
        for block in &mut self.code {
            block.clipboard = shared.clone()
        }
        self.clipboard = Some(shared);
        self
    }
    /// Makes the reader as large as its text, without room around it, for a message or a card
    /// among other things on a page that scrolls. Without it the reader fills the room it gets
    /// and scrolls by itself.
    ///
    /// ```
    /// use rusty_gui::prelude::*;
    ///
    /// let words = MarkdownView::new("See the **plan**.").with_natural_size(true);
    /// let _message = MessageBubble::new(BubbleSide::Incoming, words);
    /// ```
    #[must_use]
    pub fn with_natural_size(mut self, natural: bool) -> Self {
        self.natural = natural;
        self.setting = None;
        self.measured.take();
        self
    }
    fn pad(&self, ctx: &UiContext<'_>) -> f32 {
        if self.natural {
            0.
        } else {
            ctx.theme.spacing.s2
        }
    }
    /// Whether the last layout offered a link.
    pub(crate) fn has_links(&self) -> bool {
        self.page
            .actions
            .iter()
            .any(|a| matches!(a, Action::Link(_)))
    }
    /// Puts the keyboard on the first or last action.
    pub(crate) fn focus_edge(&mut self, first: bool) {
        self.active = if first {
            (!self.page.actions.is_empty()).then_some(0)
        } else {
            self.page.actions.len().checked_sub(1)
        };
    }
    pub(super) fn rendered(&self) -> &str {
        &self.page.text
    }

    /// Offered destination under the last pointer position, independent of keyboard focus.
    /// This is only a preview. Navigation requires a separate activation.
    #[must_use]
    pub fn hovered_link(&self) -> Option<&str> {
        match self.page.actions.get(self.hover?)? {
            Action::Link(url) => Some(url),
            _ => None,
        }
    }
    /// Takes the latest unconsumed link activation.
    pub fn take_activated_link(&mut self) -> Option<String> {
        self.activated.take()
    }
    /// Takes the zero-based task index in document order and its new state.
    pub fn take_toggled_task(&mut self) -> Option<(usize, bool)> {
        self.toggled.take()
    }
    /// Current vertical offset in logical pixels.
    #[must_use]
    pub fn scroll_offset(&self) -> f32 {
        self.offset
    }

    /// Total document height when laid out `width` logical pixels wide, including padding.
    ///
    /// The next [`Widget::layout`] call restores the real bounds; this only measures.
    pub fn content_height(&mut self, width: f32, ctx: &UiContext<'_>) -> f32 {
        self.bounds = Rect::new(0., 0., width, 0.);
        self.offset = 0.;
        self.compose(ctx);
        self.limit + self.pad(ctx) * 2.
    }

    // Parents measuring a continuous page must leave selection and scroll intact.
    // Only the first measure or a reflow needs a scratch layout.
    pub(super) fn natural_height(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        self.natural_size(width, ctx).height
    }
    fn natural_size(&self, width: f32, ctx: &UiContext<'_>) -> Size {
        let pad = self.pad(ctx) * 2.;
        let inner = (width - pad).max(0.);
        let fonts = font::generation();
        if !self.natural {
            if let Some(s) = self.setting.as_ref() {
                if s.whole && s.matches(inner, ctx, fonts) {
                    return Size::new(width, s.height + pad);
                }
            }
        }
        if let Some((s, wide)) = self.measured.borrow().as_ref() {
            if s.matches(inner, ctx, fonts) {
                return Size::new(wide + pad, s.height + pad);
            }
        }
        let mut scratch = Self::from_document(self.document.clone());
        scratch.natural = self.natural;
        scratch.content_height(width, ctx);
        let left = self.pad(ctx);
        let wide = if self.natural {
            scratch.page.right(&scratch.code_rects) - left
        } else {
            inner
        };
        let Some(setting) = scratch.setting else {
            return Size::new(width, pad);
        };
        let size = Size::new(wide + pad, setting.height + pad);
        *self.measured.borrow_mut() = Some((setting, wide));
        size
    }

    /// Brings the page to the current bounds and offset and returns its layout nodes. The
    /// document is only set again when something that shapes it changed.
    fn compose(&mut self, ctx: &UiContext<'_>) -> Vec<LayoutNode> {
        let t = ctx.theme;
        let inner = self.bounds.inset(Insets::all(self.pad(ctx)));
        let to = Point::new(inner.x, inner.y - self.offset);
        let fonts = font::generation();
        let kept = self
            .setting
            .as_mut()
            .filter(|s| s.whole && s.matches(inner.width, ctx, fonts));
        let height = if let Some(setting) = kept {
            let (dx, dy) = (to.x - setting.origin.x, to.y - setting.origin.y);
            setting.origin = to;
            let height = setting.height;
            self.shift(dx, dy);
            height
        } else {
            let (height, marks) = self.typeset(to, inner.width, ctx);
            self.setting = Some(Setting {
                theme: t.clone(),
                width: inner.width,
                compact: ctx.compact,
                scale: ctx.scale_factor,
                fonts,
                origin: to,
                height,
                stands: self.document.blocks.len(),
                whole: true,
                marks,
            });
            height
        };
        let mut children: Vec<LayoutNode> = self
            .code
            .iter_mut()
            .zip(&self.code_rects)
            .map(|(child, &rect)| child.layout(rect, ctx))
            .collect();
        let p = &t.palette;
        let mut hits = self.page.hits.iter().copied().peekable();
        let mut told = None;
        while let Some((mut r, a)) = hits.next() {
            // A link with several styles or lines is one link, told where it begins.
            if told.replace(a) == Some(a) {
                continue;
            }
            while let Some((more, _)) = hits.next_if(|&(more, b)| b == a && more.y == r.y) {
                let left = r.x.min(more.x);
                r = Rect::new(left, r.y, r.right().max(more.right()) - left, r.height);
            }
            let (name, semantics) = match &self.page.actions[a] {
                Action::Link(url) => {
                    let link = Semantics::new(AccessRole::Link);
                    ("Link", link.described(url.as_str()))
                }
                Action::Task(i) => {
                    let done = self.tasks.get(*i).copied().unwrap_or_default();
                    (
                        "Task",
                        Semantics::new(AccessRole::Checkbox)
                            .checked(done)
                            .disabled(self.fixed_tasks),
                    )
                }
                Action::Copy(_) => continue,
            };
            let said = match self.page.names[a].trim() {
                "" => name,
                said => said,
            };
            // The id follows the action, so a screen reader keeps its place across layouts.
            let node = LayoutNode::new(self.id.derived(a as u32), name, WidgetRole::Control, r)
                .with_contrast(p.text, p.bg, false)
                .with_semantics(semantics.named(said));
            children.push(node);
        }
        let corner = self.bounds;
        let pointer = self.pointer;
        self.hover = pointer.and_then(|p| self.hit(Point::new(p.x + corner.x, p.y + corner.y)));
        self.limit = (scrolled_height(height, inner) - inner.height).max(0.);
        children
    }

    fn shift(&mut self, dx: f32, dy: f32) {
        if dx == 0. && dy == 0. {
            return;
        }
        let rects = self
            .page
            .fills
            .iter_mut()
            .map(|(r, _)| r)
            .chain(self.page.fragments.iter_mut().map(|f| &mut f.rect))
            .chain(self.page.hits.iter_mut().map(|(r, _)| r))
            .chain(&mut self.code_rects);
        for r in rects {
            r.x += dx;
            r.y += dy;
        }
    }

    /// Sets the document with its first block at `origin`, except for the blocks that stand from
    /// the last time. Returns its height and what the page had before each block.
    fn typeset(&mut self, origin: Point, width: f32, ctx: &UiContext<'_>) -> (f32, Vec<Mark>) {
        let kept = self
            .setting
            .take()
            .filter(|s| s.matches(width, ctx, font::generation()));
        let (mut marks, stands) = kept.map_or((Vec::new(), 0), |s| {
            self.shift(origin.x - s.origin.x, origin.y - s.origin.y);
            (s.marks, s.stands)
        });
        let from = marks.get(stands).copied();
        let from = from.unwrap_or_else(|| Page::default().mark(0., 0));
        let before = self.page.text.clone();
        let gone = self.page.actions.split_off(from.actions);
        self.page.return_to(&from);
        self.code_rects.truncate(from.code);
        marks.truncate(stands);
        #[cfg(test)]
        {
            self.typeset_count += self.document.blocks.len() - stands;
        }
        let mut setter = Setter {
            page: std::mem::take(&mut self.page),
            code: &mut self.code,
            code_rects: std::mem::take(&mut self.code_rects),
            tasks: from.tasks,
            lists: 0,
            ctx,
        };
        let mut y = from.y;
        for (i, block) in self.document.blocks.iter().enumerate().skip(stands) {
            marks.push(setter.page.mark(y, setter.tasks));
            if i > 0 {
                y += ctx.theme.spacing.s3;
                setter.page.between("\n\n");
            }
            y += setter.block(block, origin.x, origin.y + y, width);
        }
        marks.push(setter.page.mark(y, setter.tasks));
        (self.page, self.code_rects) = (setter.page, setter.code_rects);
        self.page.name(from.fragments, None);
        // An action that is no longer the same one must not receive the press or focus.
        for held in [&mut self.active, &mut self.hover, &mut self.pressed] {
            *held = held.filter(|&i| {
                i < from.actions || gone.get(i - from.actions) == self.page.actions.get(i)
            });
        }
        self.keep_chosen(&before);
        (y, marks)
    }

    pub(super) fn scroll(&mut self, to: f32, ctx: &UiContext<'_>) -> bool {
        let next = to.clamp(0., self.limit);
        if next == self.offset {
            return false;
        }
        self.offset = next;
        self.compose(ctx);
        true
    }
    fn point(&mut self, pos: Point) {
        let corner = self.bounds;
        self.pointer = Some(Point::new(pos.x - corner.x, pos.y - corner.y));
    }
    pub(super) fn hit(&self, p: Point) -> Option<usize> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        self.page
            .hits
            .iter()
            .find(|(r, _)| r.contains_half_open(p))
            .map(|&(_, i)| i)
    }
    fn visit(&mut self, back: bool, ctx: &UiContext<'_>) -> EventResponse {
        let count = self.page.actions.len();
        let next = if back {
            self.active.unwrap_or(count).checked_sub(1)
        } else {
            Some(self.active.map_or(0, |i| i + 1)).filter(|&i| i < count)
        };
        if next.is_none() && ctx.is_focused(self.id) {
            return EventResponse::IGNORED;
        }
        self.active = next;
        if let Some((r, _)) = self.page.hits.iter().find(|(_, a)| Some(*a) == next) {
            let inset = ctx.theme.spacing.s2;
            // Keep short snippets visible with the focused Copy action.
            let r = self
                .focused_code()
                .map(|i| self.code[i].bounds())
                .filter(|b| b.height + 2. * inset <= self.bounds.height)
                .unwrap_or(*r);
            let delta = (r.y - self.bounds.y - inset).min(0.)
                + (r.bottom() - self.bounds.bottom() + inset).max(0.);
            self.scroll(self.offset + delta, ctx);
        }
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn activate(&mut self, a: usize) {
        match self.page.actions.get(a) {
            Some(Action::Link(url)) => self.activated = Some(url.clone()),
            Some(&Action::Task(_)) if self.fixed_tasks => {}
            Some(&Action::Task(i)) => {
                if let Some(task) = self.tasks.get_mut(i) {
                    *task = !*task;
                    self.toggled = Some((i, *task));
                }
            }
            Some(&Action::Copy(i)) => {
                if let Some(code) = self.code.get_mut(i) {
                    code.copy();
                }
            }
            None => {}
        }
    }

    fn focused_code(&self) -> Option<usize> {
        match self.page.actions.get(self.active?) {
            Some(Action::Copy(i)) => Some(*i),
            _ => None,
        }
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        let ignored = EventResponse::IGNORED;
        match *e {
            Event::FocusLost => {
                self.pointer = None;
                self.hover = None;
                self.pressed = None;
                self.active = None;
                self.choosing = false;
                self.chosen = None;
                self.tell_code();
                repaint
            }
            Event::PointerMove(pos) => {
                self.point(pos);
                if let Some(chosen) = self.chosen.filter(|_| self.choosing) {
                    self.hover = self.hit(pos);
                    if !self.still.moved(pos) {
                        return repaint;
                    }
                    // Beyond an edge the page follows.
                    let edge = pos.y - pos.y.clamp(self.bounds.y, self.bounds.bottom());
                    self.scroll(self.offset + edge.clamp(-24., 24.), ctx);
                    let head = self.byte_at(pos, ctx);
                    self.choose(chosen.anchor, head);
                    if head != chosen.anchor {
                        self.pressed = None;
                    }
                    return EventResponse {
                        cursor: Some(CursorIcon::Text),
                        ..repaint
                    };
                }
                let hit = self.hit(pos);
                let changed = hit != self.hover;
                self.hover = hit;
                let cursor = match hit {
                    Some(_) => Some(CursorIcon::Pointer),
                    None => self.over_text(pos).then_some(CursorIcon::Text),
                };
                EventResponse {
                    cursor,
                    needs_repaint: changed,
                    ..ignored
                }
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count,
                ..
            } if self.over_text(pos) => {
                self.active = None;
                self.pressed = None;
                self.choosing = false;
                match self.link_text(pos).filter(|_| ctx.compact && count == 2) {
                    // A finger that rests on a link means all of it.
                    Some(link) => self.choose(link.start, link.end),
                    None => self.choose_around(self.byte_at(pos, ctx), count),
                }
                self.offer_chosen();
                EventResponse {
                    request_focus: true,
                    ..repaint
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
                ..
            } => {
                self.point(pos);
                self.active = self.hit(pos);
                self.pressed = self.active;
                self.hover = self.active;
                let words = self.over_text(pos);
                let from = self.chosen.filter(|_| modifiers.shift).map(|c| c.anchor);
                self.choosing = words || from.is_some() && self.bounds.contains_half_open(pos);
                self.still = StillPress::at(pos);
                if self.choosing {
                    let head = self.byte_at(pos, ctx);
                    self.choose(from.unwrap_or(head), head);
                    if from.is_some_and(|anchor| anchor != head) {
                        self.pressed = None;
                    }
                } else {
                    self.chosen = None;
                    self.tell_code();
                }
                if self.bounds.contains_half_open(pos) {
                    EventResponse {
                        request_focus: true,
                        ..repaint
                    }
                } else {
                    EventResponse {
                        release_focus: ctx.is_focused(self.id),
                        needs_repaint: true,
                        ..ignored
                    }
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.point(pos);
                let hit = self.hit(pos);
                let changed = hit != std::mem::replace(&mut self.hover, hit);
                if std::mem::take(&mut self.choosing) && self.pressed.is_none() {
                    self.offer_chosen();
                    return repaint;
                }
                if let Some(a) = self.pressed.take() {
                    if self.hit(pos) == Some(a) {
                        self.activate(a)
                    }
                    repaint
                } else {
                    EventResponse {
                        needs_repaint: changed,
                        ..ignored
                    }
                }
            }
            Event::Scroll {
                pos,
                delta_y,
                modifiers,
                ..
            } if self.bounds.contains_half_open(pos) && !modifiers.shift => {
                self.point(pos);
                if self.scroll(self.offset + delta_y, ctx) {
                    repaint
                } else {
                    // The wheel can be the first to tell where the pointer stands.
                    let hit = self.hit(pos);
                    EventResponse {
                        needs_repaint: hit != std::mem::replace(&mut self.hover, hit),
                        ..ignored
                    }
                }
            }
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } => self.visit(modifiers.shift, ctx),
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let step = ctx.theme.spacing.s8;
                let command = crate::event::is_shortcut(modifiers);
                if let (Key::Character(ch), true) = (key, command) {
                    let done = match ch.to_ascii_lowercase() {
                        'a' => {
                            self.choose(0, self.page.text.len());
                            true
                        }
                        'c' => self.copy_chosen(),
                        _ => false,
                    };
                    return if done { repaint } else { ignored };
                }
                let chosen = self.chosen.filter(|c| c.anchor != c.head);
                let next = match key {
                    Key::ArrowLeft | Key::ArrowRight if modifiers.shift && chosen.is_some() => {
                        self.extend(key == Key::ArrowLeft);
                        return repaint;
                    }
                    Key::Escape if chosen.is_some() => {
                        self.chosen = None;
                        self.tell_code();
                        return repaint;
                    }
                    Key::ArrowLeft | Key::ArrowRight if self.focused_code().is_none() => {
                        return self.visit(key == Key::ArrowLeft, ctx);
                    }
                    Key::Enter | Key::Character(' ') => {
                        if let Some(a) = self.active {
                            self.activate(a);
                            return repaint;
                        }
                        return ignored;
                    }
                    Key::Escape => {
                        self.active = None;
                        self.pressed = None;
                        return EventResponse {
                            release_focus: true,
                            ..repaint
                        };
                    }
                    Key::ArrowUp => self.offset - step,
                    Key::ArrowDown => self.offset + step,
                    Key::PageUp => self.offset - self.bounds.height + step,
                    Key::PageDown => self.offset + self.bounds.height - step,
                    Key::Home => 0.,
                    Key::End => self.limit,
                    _ => return ignored,
                };
                if self.scroll(next, ctx) {
                    repaint
                } else {
                    ignored
                }
            }
            _ => ignored,
        }
    }
}

impl Widget for MarkdownView {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        if self.natural {
            let widest = ctx.theme.control_heights.md * 24.;
            let width = if c.max_width.is_finite() {
                c.max_width
            } else {
                widest
            };
            let size = self.natural_size(width, ctx);
            return c.constrain(Size::new(size.width.ceil(), size.height.ceil()));
        }
        full(
            c,
            if c.max_height.is_finite() {
                c.max_height
            } else {
                ctx.theme.control_heights.md * 12.
            },
            ctx.theme,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut children = self.compose(ctx);
        if self.offset > self.limit {
            self.offset = self.limit;
            children = self.compose(ctx);
        }
        let p = &ctx.theme.palette;
        let words = self.page.text.trim_end();
        let end = words.len();
        let chosen = self.chosen.map_or(0..0, |c| {
            c.anchor.min(c.head).min(end)..c.anchor.max(c.head).min(end)
        });
        LayoutNode::new(self.id, "MarkdownView", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Document)
                    .named("Formatted text")
                    .with_text_value(words)
                    .with_text_selection(chosen)
                    .read_only(true),
            )
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_contrast(p.text, p.bg, false)
            .with_children(children)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let radius = CornerRadii::all(t.radii.xs);
        let visible = ctx.is_focus_visible(self.id);
        if visible {
            focus(c, self.bounds, CornerRadii::all(t.radii.md), t)
        }
        c.push_clip(self.bounds);
        // A page can show a part of the text only.
        let seen = c.current_clip();
        for &(rect, color) in &self.page.fills {
            c.fill_rect(rect, color)
        }
        for &(r, a) in &self.page.hits {
            if r.intersection(&seen).is_none() || matches!(self.page.actions[a], Action::Copy(_)) {
                continue;
            }
            if self.pressed == Some(a) || self.hover == Some(a) {
                c.fill_rounded_rect(
                    r,
                    radius,
                    if self.pressed == Some(a) {
                        p.press
                    } else {
                        p.hover
                    },
                );
            }
            if visible && self.active == Some(a) {
                focus(c, r, radius, t)
            }
            if let Action::Task(i) = self.page.actions[a] {
                let size = t.control_heights.xs - s.s2;
                let check = Rect::new(
                    r.center().x - size * 0.5,
                    r.center().y - size * 0.5,
                    size,
                    size,
                );
                if self.tasks[i] {
                    c.fill_rounded_rect(check, radius, p.accent);
                    draw_icon(
                        c,
                        check.inset(Insets::all(s.s0_5)),
                        IconName::Check,
                        t.focus_width,
                        p.accent_text,
                    );
                } else {
                    c.stroke_rounded_rect(check, radius, t.focus_width * 0.75, p.muted);
                }
            }
        }
        // Code in a line has a ground of its own, below what is chosen.
        for f in self.page.fragments.iter().filter(|f| f.style.code) {
            if f.rect.intersection(&seen).is_some() {
                let h = font::measure_text(&f.text, f.size, f.style.weight).height;
                let y = f.rect.center().y - h * 0.5;
                let ground = Rect::new(f.rect.x, y, f.rect.width, h);
                c.fill_rounded_rect(ground, radius, p.surface_raised);
            }
        }
        if ctx.is_focused(self.id) {
            self.paint_chosen(c, ctx);
        }
        for f in &self.page.fragments {
            if f.rect.intersection(&seen).is_none() {
                continue;
            }
            let m = font::measure_text(&f.text, f.size, f.style.weight);
            let r = Rect::new(
                f.rect.x + f.inset,
                f.rect.center().y - m.height * 0.5,
                m.width,
                m.height,
            );
            let color = if f.style.link.is_some() {
                ink(p.accent_ink, p.bg, t)
            } else {
                p.text
            };
            if f.style.italic {
                // Synthetic oblique for the weight-only font API. Shear narrow
                // horizontal bands of the same shaped run without moving its baseline.
                let pixel = 1. / ctx.scale_factor.max(1.);
                let top_px = (r.y / pixel).floor() as i32;
                let bottom_px = (r.bottom() / pixel).ceil() as i32;
                for scanline in top_px..bottom_px {
                    let top = scanline as f32 * pixel;
                    c.push_clip(Rect::new(r.x - s.s1, top, r.width + s.s2, pixel));
                    let shift = (r.center().y - top) * 0.18;
                    c.draw_text(
                        &f.text,
                        Point::new(r.x + shift, r.y),
                        f.size,
                        f.style.weight,
                        color,
                    );
                    c.pop_clip();
                }
            } else {
                c.draw_text(&f.text, Point::new(r.x, r.y), f.size, f.style.weight, color);
            }
            if f.style.strike {
                c.fill_rect(
                    Rect::new(r.x, r.center().y, r.width, t.focus_width * 0.5),
                    color,
                )
            }
            if f.style.link.is_some() {
                // The space where a line breaks is not part of what a person sees.
                let words = f.text.trim_end();
                let width = if words.len() < f.text.len()
                    && bidi::strong(words) != Some(Direction::RightToLeft)
                {
                    font::measure_text(words, f.size, f.style.weight).width
                } else {
                    r.width
                };
                c.fill_rect(
                    Rect::new(r.x, r.bottom() - s.s0_5, width, t.focus_width * 0.5),
                    color,
                )
            }
        }
        for (i, child) in self.code.iter().enumerate() {
            if child.bounds().intersection(&seen).is_some() {
                let focused = (visible && self.focused_code() == Some(i)).then_some(child.id());
                child.paint(c, &UiContext { focused, ..*ctx });
            }
        }
        if self.limit > 0. {
            let h = self.bounds.height;
            let thumb = (h * h / (h + self.limit)).max(t.control_heights.xs).min(h);
            let y = self.bounds.y + (h - thumb) * self.offset / self.limit;
            c.fill_rounded_rect(
                Rect::new(self.bounds.right() - s.s1, y, s.s1, thumb),
                CornerRadii::all(t.radii.pill),
                p.muted,
            );
        }
        c.pop_clip();
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let hit = self
            .page
            .hits
            .iter()
            .map(|&(_, a)| a)
            .find(|&a| self.id.derived(a as u32) == target);
        let Some(a) = hit else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        match action {
            AccessAction::Press => self.activate(a),
            AccessAction::Focus => {}
            _ => return EventResponse::IGNORED,
        }
        self.active = Some(a);
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut resp = self.input(e, ctx);
        let selected = self.focused_code();
        for (i, child) in self.code.iter_mut().enumerate() {
            let focused = (ctx.is_focused(self.id) && selected == Some(i)).then_some(child.id());
            let route = match *e {
                Event::FocusLost | Event::Tick { .. } => true,
                Event::Scroll { pos, .. } => !resp.handled && self.bounds.contains_half_open(pos),
                Event::KeyDown {
                    key: Key::ArrowLeft | Key::ArrowRight,
                    ..
                } => focused.is_some(),
                _ => false,
            };
            if route {
                resp = resp.merge(child.handle_event(e, &UiContext { focused, ..*ctx }))
            }
            let is_copy = |a: Option<usize>| matches!(a.and_then(|a|self.page.actions.get(a)),Some(Action::Copy(j)) if *j==i);
            child.pointer_state(is_copy(self.hover), is_copy(self.pressed));
            resp.request_tick |= child.feedback();
        }
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::headless::HeadlessHost;

    #[test]
    fn a_newer_document_replaces_the_page_on_screen() {
        let mut h = HeadlessHost::new(
            MarkdownView::new("short"),
            Theme::default_dark(),
            360,
            240,
            1.,
            false,
        );
        h.layout();
        h.widget
            .set_document(parse("short and a [link](https://example.com)"));
        assert_eq!(h.layout().children.len(), 1, "the new link is on the page");
    }

    /// Every state of an answer that grows, at a width that also changes, looks as if it had been
    /// set at once.
    #[test]
    fn a_growing_answer_stands_as_if_it_was_set_at_once() {
        const ANSWER: &str = "# Title\n\nSome **bold** words and a [link](https://example.com/a), \
            שלום.\n\n- one\n- [ ] two\n  - [x] three\n\n```rust\nlet a = 1;\n\nlet b = 2;\n```\n\n\
            > a quote\n> - with a list\n\n| a | b |\n|---|---|\n| 1 | [2](https://example.com/b) |\n\n\
            1. last\n2. words\n\n---\n\nThe end";
        let theme = Theme::default_dark();
        let ctx = UiContext {
            theme: &theme,
            focused: None,
            scale_factor: 2.,
            compact: false,
            focus_visible: false,
        };
        let state = |view: &mut MarkdownView, width: f32, y: f32| {
            let nodes = view.layout(Rect::new(8., y, width, 4_000.), &ctx).children;
            let page = &view.page;
            let hits: Vec<_> = nodes.iter().map(|n| (n.bounds, n.label.clone())).collect();
            let words: Vec<_> = (page.fragments.iter())
                .map(|f| (f.rect, f.text.clone(), f.bytes.clone()))
                .collect();
            let names = page.names.clone();
            (
                hits,
                words,
                names,
                page.text.clone(),
                page.fills.clone(),
                view.tasks.clone(),
            )
        };
        let mut grown = MarkdownView::new("");
        for (i, at) in (0..=ANSWER.len())
            .filter(|&i| ANSWER.is_char_boundary(i))
            .enumerate()
        {
            let width = if i % 40 < 30 { 420. } else { 260. };
            grown.set_document(parse(&ANSWER[..at]));
            let y = (i % 3) as f32 * 16.;
            let mut fresh = MarkdownView::new(&ANSWER[..at]);
            let (a, b) = (state(&mut grown, width, y), state(&mut fresh, width, y));
            assert_eq!(a, b, "{:?}", &ANSWER[..at]);
        }
        // It shrinks when somebody edits the question.
        grown.set_document(parse("# Title"));
        let mut fresh = MarkdownView::new("# Title");
        assert_eq!(state(&mut grown, 420., 0.), state(&mut fresh, 420., 0.));
    }

    #[test]
    fn a_word_added_to_a_long_answer_sets_only_its_last_block() {
        let mut answer = "Some words\n\n```\nlet a = 1;\n```\n\n".repeat(200);
        answer += "The end";
        let mut h = HeadlessHost::new(
            MarkdownView::new(answer.as_str()),
            Theme::default_dark(),
            360,
            240,
            1.,
            false,
        );
        h.layout();
        let count = h.widget.typeset_count;
        for _ in 0..10 {
            answer += " word";
            h.widget.set_document(parse(&answer));
            h.layout();
        }
        assert_eq!(h.widget.typeset_count, count + 10);
    }

    #[test]
    fn scrolling_moves_the_page_without_setting_it_again() {
        let source = "A [link](https://example.com)\n\n```\nx\n```\n\n".repeat(20);
        let mut h = HeadlessHost::new(
            MarkdownView::new(source),
            Theme::default_dark(),
            360,
            240,
            1.,
            false,
        );
        let before = h.layout();
        let count = h.widget.typeset_count;
        h.dispatch(&Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 0.,
            delta_y: 50.,
            modifiers: Default::default(),
        });
        let after = h.layout();
        assert_eq!(h.widget.typeset_count, count);
        assert_eq!(before.children.len(), after.children.len());
        for (a, b) in before.children.iter().zip(&after.children) {
            assert_eq!(a.id, b.id);
            assert!((a.bounds.y - b.bounds.y - 50.).abs() < 0.01);
        }
    }
}
