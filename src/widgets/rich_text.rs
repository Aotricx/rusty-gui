//! Selectable inline text, decorations, and keyboard-accessible links.

use super::{
    card::{focus, ink},
    copy_size,
};
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, Key,
    LayoutNode, MouseButton, Point, Rect, Semantics, Size, Tone, UiContext, Widget, WidgetId,
    WidgetRole,
    accessibility::text_edit::{self, TextEdit},
    clipboard::{Clipboard, SystemClipboard},
    font,
    input::{CursorIcon, StillPress},
    text::{
        Edit, EditorState, Selection, TextLayout, WrapMode, clamp_to_grapheme_boundary,
        layout::StyleRun, next_grapheme,
    },
};
use std::{borrow::Cow, ops::Range};

/// A styled substring of a rich text document. A cluster crossing a style
/// boundary inherits the style of its first scalar.
#[derive(Debug, Clone, Default)]
pub struct TextSpan {
    text: String,
    pub(super) weight: FontWeight,
    pub(super) tone: Option<Tone>,
    underline: bool,
    code: bool,
    link: Option<u64>,
}
impl TextSpan {
    /// Creates an undecorated span in the primary text color.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
    /// The same style on other words.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// Sets the typographic weight.
    #[must_use]
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }
    /// Sets the semantic foreground tone, with an AA contrast fallback.
    #[must_use]
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = Some(tone);
        self
    }
    /// Underlines the span.
    #[must_use]
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    /// Adds a neutral rounded inline code background.
    #[must_use]
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }
    /// Makes the span a link. Activation reports this application-owned identifier.
    #[must_use]
    pub fn link(mut self, id: u64) -> Self {
        self.link = Some(id);
        self
    }
}

/// How strongly a [`Highlight`] stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HighlightKind {
    /// An ordinary match (for example every occurrence of a search term).
    #[default]
    Match,
    /// The current match (for example the occurrence a search is focused on).
    Active,
}

/// A background highlight over a byte range of the plain text, drawn under the text and
/// under any selection. Ranges index [`RichText::plain_text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Highlight {
    /// UTF-8 byte range of the highlighted text.
    pub range: Range<usize>,
    /// Emphasis level.
    pub kind: HighlightKind,
}

impl Highlight {
    /// An ordinary match highlight over `range`.
    #[must_use]
    pub fn new(range: Range<usize>) -> Self {
        Self {
            range,
            kind: HighlightKind::Match,
        }
    }

    /// Marks this highlight as the current match.
    #[must_use]
    pub fn active(mut self) -> Self {
        self.kind = HighlightKind::Active;
        self
    }

    /// Theme-token background for this highlight over the page background.
    fn background(&self, t: &crate::Theme) -> crate::Color {
        let amount = match self.kind {
            HighlightKind::Match => 0.28,
            HighlightKind::Active => 0.55,
        };
        t.palette.bg.mix(t.palette.warning, amount)
    }
}

struct Fragment {
    span: usize,
    bytes: Range<usize>,
    bounds: Rect,
    inset: f32,
    /// What to draw where it is not just the text of `bytes`; see [`TextPiece`].
    alone: Option<String>,
}

/// Selectable read-only text. Tab and arrow keys visit links, Enter and Space
/// activate them, and primary+A/C select and copy the underlying plain text.
pub struct RichText {
    id: WidgetId,
    pub(super) spans: Vec<TextSpan>,
    editor: EditorState,
    clipboard: Box<dyn Clipboard>,
    layout: TextLayout,
    bounds: Rect,
    fragments: Vec<Fragment>,
    height: f32,
    hover: Option<usize>,
    active: Option<usize>,
    pressed: Option<usize>,
    dragging: bool,
    still: StillPress,
    activated: Option<u64>,
    pub(super) wrap: WrapMode,
    pub(super) ellipsis: bool,
    font_size: Option<f32>,
    scale: f32,
    highlights: Vec<Highlight>,
    /// Highlight indices by start, each with the furthest end up to it, so a fragment only
    /// looks at the highlights near it.
    by_start: Vec<(usize, usize)>,
    pub(super) center_single_line: bool,
    tab_stop: Option<bool>,
}
impl RichText {
    /// Builds one document from the supplied spans.
    pub fn new(spans: impl IntoIterator<Item = TextSpan>) -> Self {
        let spans: Vec<_> = spans.into_iter().collect();
        let text: String = spans.iter().map(|s| s.text.as_str()).collect();
        let mut editor = EditorState::multiline(text);
        editor.selection = Selection::caret(0);
        Self {
            id: WidgetId::next(),
            spans,
            editor,
            clipboard: Box::new(SystemClipboard::new()),
            layout: TextLayout::single_line("", 0., FontWeight::Regular),
            bounds: Rect::ZERO,
            fragments: vec![],
            height: 1.,
            hover: None,
            active: None,
            pressed: None,
            dragging: false,
            still: StillPress::default(),
            activated: None,
            wrap: WrapMode::Word,
            ellipsis: false,
            font_size: None,
            scale: 1.0,
            highlights: vec![],
            by_start: vec![],
            center_single_line: false,
            tab_stop: None,
        }
    }
    /// Shows other words in the same widget. The selection and the highlights belonged to the old
    /// ones and are let go.
    pub fn set_spans(&mut self, spans: impl IntoIterator<Item = TextSpan>) {
        let next = Self::new(spans);
        self.spans = next.spans;
        self.editor = next.editor;
        self.layout = next.layout;
        self.fragments = next.fragments;
        self.highlights = next.highlights;
        self.by_start = next.by_start;
        (self.hover, self.active, self.pressed) = (None, None, None);
        self.dragging = false;
    }
    /// Sets the line breaking strategy.
    #[must_use]
    pub fn wrap(mut self, wrap: WrapMode) -> Self {
        self.wrap = wrap;
        self
    }
    /// Sets an explicit font size in logical pixels (for example `theme.type_scale.heading`),
    /// replacing the theme's body copy size. Headings built this way stay selectable rich
    /// text with links, spans and copy. Non-finite or non-positive sizes are ignored.
    #[must_use]
    pub fn with_font_size(mut self, size: f32) -> Self {
        self.font_size = (size.is_finite() && size > 0.0).then_some(size);
        self
    }
    /// Whether Tab stops here, so that the keyboard can select and copy the text. Without this it
    /// stops at text with links only. A click or a screen reader always gets there.
    #[must_use]
    pub fn with_tab_stop(mut self, stops: bool) -> Self {
        self.tab_stop = Some(stops);
        self
    }
    fn tab_index(&self) -> i32 {
        let links = || self.spans.iter().any(|s| s.link.is_some());
        if self.tab_stop.unwrap_or_else(links) {
            0
        } else {
            -1
        }
    }
    /// Multiplies the effective font size (body copy unless [`Self::with_font_size`] is set).
    /// Non-finite or non-positive factors are ignored.
    #[must_use]
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        self
    }
    /// Effective font size in logical pixels under `ctx`.
    #[must_use]
    pub fn font_size(&self, ctx: &UiContext<'_>) -> f32 {
        self.font_size.unwrap_or_else(|| copy_size(ctx)) * self.scale
    }
    /// Overrides the system clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Box::new(clipboard);
        self
    }
    /// The concatenated text of every span. Byte offsets for selections and highlights
    /// index this string.
    #[must_use]
    pub fn plain_text(&self) -> &str {
        self.editor.text()
    }
    /// Selects `range` of [`Self::plain_text`] from outside the widget (for example one slice of
    /// a transcript-wide selection). Offsets are clamped to the text and snapped to grapheme
    /// boundaries; an empty range collapses to a caret. Does not require focus.
    pub fn set_selection(&mut self, range: Range<usize>) {
        let text = self.editor.text();
        let snap = |at: usize| clamp_to_grapheme_boundary(text, at.min(text.len()));
        let (start, end) = (snap(range.start), snap(range.end));
        self.editor.selection = Selection::new(start.min(end), end.max(start));
    }
    /// Builder form of [`Self::set_selection`].
    #[must_use]
    pub fn with_selection(mut self, range: Range<usize>) -> Self {
        self.set_selection(range);
        self
    }
    /// Collapses the selection to a caret at the start.
    pub fn clear_selection(&mut self) {
        self.editor.selection = Selection::caret(0);
    }
    /// The selected byte range of [`Self::plain_text`] (empty when nothing is selected).
    #[must_use]
    pub fn selection(&self) -> Range<usize> {
        self.editor.selection.range()
    }
    /// Replaces the background highlights. Ranges are clamped to the text and snapped to
    /// grapheme boundaries; empty ranges are dropped.
    pub fn set_highlights(&mut self, highlights: impl IntoIterator<Item = Highlight>) {
        let text = self.editor.text();
        let snap = |at: usize| clamp_to_grapheme_boundary(text, at.min(text.len()));
        self.highlights = highlights
            .into_iter()
            .filter_map(|h| {
                let (start, end) = (snap(h.range.start), snap(h.range.end));
                (start < end).then_some(Highlight {
                    range: start..end,
                    kind: h.kind,
                })
            })
            .collect();
        let mut order: Vec<usize> = (0..self.highlights.len()).collect();
        order.sort_by_key(|&i| self.highlights[i].range.start);
        let mut furthest = 0;
        self.by_start = order
            .into_iter()
            .map(|i| {
                furthest = furthest.max(self.highlights[i].range.end);
                (i, furthest)
            })
            .collect();
    }
    /// Builder form of [`Self::set_highlights`].
    #[must_use]
    pub fn with_highlights(mut self, highlights: impl IntoIterator<Item = Highlight>) -> Self {
        self.set_highlights(highlights);
        self
    }
    /// Removes every highlight.
    pub fn clear_highlights(&mut self) {
        self.highlights.clear();
        self.by_start.clear();
    }
    /// The active highlights.
    #[must_use]
    pub fn highlights(&self) -> &[Highlight] {
        &self.highlights
    }
    /// The laid-out text from the most recent layout pass, for application hit-testing and
    /// selection geometry. Coordinates are relative to the widget's top-left; lines are
    /// spaced by the widget's own row height, not [`TextLayout`] line bounds.
    #[must_use]
    pub fn text_layout(&self) -> &TextLayout {
        &self.layout
    }
    /// Returns the selected plain text in document order.
    #[must_use]
    pub fn selected_text(&self) -> &str {
        self.editor.selected_text()
    }
    /// Takes the most recent unconsumed activation.
    pub fn take_activated(&mut self) -> Option<u64> {
        self.activated.take()
    }
    /// Number of visual lines at the current width.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.layout.lines.len()
    }
    pub(super) fn display_text(&self) -> &str {
        self.layout.text()
    }

    /// The highlights that touch `range`, in the order they were given.
    fn highlights_in(&self, range: Range<usize>) -> Vec<&Highlight> {
        let from = self
            .by_start
            .partition_point(|&(_, end)| end <= range.start);
        let to = self
            .by_start
            .partition_point(|&(i, _)| self.highlights[i].range.start < range.end);
        let mut found: Vec<usize> = self
            .by_start
            .get(from..to)
            .unwrap_or_default()
            .iter()
            .map(|&(i, _)| i)
            .filter(|&i| self.highlights[i].range.end > range.start)
            .collect();
        found.sort_unstable();
        found.into_iter().map(|i| &self.highlights[i]).collect()
    }

    fn target(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.xs
        }
    }
    fn row_height(&self, ctx: &UiContext<'_>) -> f32 {
        let lh = font::line_height(self.font_size(ctx));
        if self.spans.iter().any(|s| s.link.is_some()) {
            lh.max(Self::target(ctx))
        } else {
            lh + ctx.theme.spacing.s1
        }
    }
    fn shape(&self, width: f32, ctx: &UiContext<'_>) -> (TextLayout, Vec<StyleRun>) {
        let size = self.font_size(ctx);
        let text = self.editor.text();
        let mut styles = Vec::with_capacity(self.spans.len());
        let mut raw = 0;
        let mut start = 0;
        for span in &self.spans {
            raw += span.text.len();
            let mut end = clamp_to_grapheme_boundary(text, raw);
            if end < raw {
                end = next_grapheme(text, end);
            }
            let mut padding = if span.code { ctx.theme.spacing.s1 } else { 0. };
            if span.link.is_some() {
                let w = font::measure_text(&text[start..end], size, span.weight).width;
                padding = padding.max((Self::target(ctx) - w) * 0.5);
            }
            styles.push(StyleRun {
                range: start..end,
                weight: span.weight,
                padding,
                font: None,
            });
            start = end;
        }
        if self.ellipsis {
            let weight = self.spans[0].weight;
            let first = text.split(['\r', '\n']).next().unwrap_or_default();
            let full = TextLayout::single_line(first, size, weight);
            if first.len() == text.len() && full.size.width <= width {
                return (full, styles);
            }
            let room = width - font::measure_text("…", size, weight).width;
            let mut end;
            if full.has_rtl() {
                end = full.fitting(room);
                // The last letter can be wider without the one it was joined to.
                let wide = |end| {
                    let cut = format!("{}…", &first[..end]);
                    font::measure_text(&cut, size, weight).width > width
                };
                while end > 0 && wide(end) {
                    end = crate::text::prev_grapheme(first, end);
                }
            } else {
                end = full.hit_test(Point::new(room, 0.)).byte;
                if full.x_for_byte(0, end) > room {
                    end = crate::text::prev_grapheme(first, end);
                }
            }
            let truncated = if room >= 0. {
                format!("{}…", &first[..end])
            } else {
                String::new()
            };
            styles[0].range.end = truncated.len();
            return (TextLayout::single_line(&truncated, size, weight), styles);
        }
        (
            TextLayout::styled(
                text,
                size,
                FontWeight::Regular,
                self.wrap,
                Some(width),
                &styles,
            ),
            styles,
        )
    }

    fn visible_end(&self) -> usize {
        let displayed = self.layout.text();
        if self.ellipsis && displayed != self.editor.text() {
            displayed.strip_suffix('…').unwrap_or(displayed).len()
        } else {
            self.editor.text().len()
        }
    }

    // Preserve the full selectable area even when a short line occupies only
    // part of a minimum-size target. Selection, paint and hit testing share it.
    fn text_origin(&self) -> Point {
        if self.center_single_line && self.layout.lines.len() == 1 {
            Point::new(
                self.bounds.x + (self.bounds.width - self.layout.size.width).max(0.) * 0.5,
                self.bounds.y + (self.bounds.height - self.height).max(0.) * 0.5,
            )
        } else {
            Point::new(self.bounds.x, self.bounds.y)
        }
    }

    fn local(&self, p: Point) -> Point {
        let lh = self.layout.lines[0].bounds.height;
        let origin = self.text_origin();
        let mut x = p.x - origin.x;
        if self.ellipsis {
            let end = self.visible_end();
            let dots = self.layout.pieces(0, end..self.layout.text().len());
            x = match dots.first() {
                Some(dots) if dots.rtl => x.max(dots.x + dots.width),
                Some(dots) => x.min(dots.x),
                None if self.layout.has_rtl() => x,
                None => x.min(self.layout.x_for_byte(0, end)),
            };
        }
        Point::new(x, (p.y - origin.y) * lh / self.height)
    }
    fn link_at(&self, p: Point) -> Option<usize> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        self.fragments
            .iter()
            .find(|f| f.bounds.contains_half_open(p) && self.spans[f.span].link.is_some())
            .map(|f| f.span)
    }
    fn visit(&mut self, backward: bool) -> bool {
        let mut links = self
            .spans
            .iter()
            .enumerate()
            .filter(|(i, s)| s.link.is_some() && self.fragments.iter().any(|f| f.span == *i))
            .map(|(i, _)| i);
        let next = if backward {
            links.rev().find(|&i| self.active.is_none_or(|a| i < a))
        } else {
            links.find(|&i| self.active.is_none_or(|a| i > a))
        };
        if next.is_some() {
            self.active = next;
        }
        next.is_some()
    }
    fn stop_drag(&mut self) {
        self.dragging = false;
        self.pressed = None;
        self.editor.pointer_up();
    }
}

/// What a text is called: its own words, of a long one the first.
fn opening(text: &str) -> &str {
    const MOST: usize = 160;
    let text = text.trim();
    match text.char_indices().nth(MOST) {
        Some((end, _)) => {
            let cut = &text[..end];
            cut.rsplit_once(char::is_whitespace).map_or(cut, |c| c.0)
        }
        None if text.is_empty() => "Empty text",
        None => text,
    }
}

impl Widget for RichText {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (l, _) = self.shape(c.max_width, ctx);
        // Only links and words worth copying are pressed. Others take the room of words.
        let min = if self.tab_index() == 0 {
            Self::target(ctx)
        } else {
            0.
        };
        c.constrain(Size::new(
            l.size.width.max(min),
            (l.lines.len() as f32 * self.row_height(ctx)).max(min),
        ))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let (layout, styles) = self.shape(bounds.width, ctx);
        self.layout = layout;
        // A label stays where the interface has it. Text takes the side it is read from.
        if !self.ellipsis && !(self.center_single_line && self.layout.lines.len() == 1) {
            self.layout.align_to(bounds.width);
        }
        self.height = self.row_height(ctx);
        self.fragments.clear();
        let t = ctx.theme;
        let mut children = vec![];
        let origin = self.text_origin();
        for (i, line) in self.layout.lines.iter().enumerate() {
            let y = origin.y + i as f32 * self.height;
            if y >= bounds.bottom() {
                break;
            }
            let first = styles.partition_point(|s| s.range.end <= line.range.start);
            for (span, style) in styles.iter().enumerate().skip(first) {
                if style.range.start >= line.range.end {
                    break;
                }
                let start = style.range.start.max(line.range.start);
                let end = style.range.end.min(line.range.end);
                if end <= start {
                    continue;
                }
                let s = &self.spans[span];
                let hl = self
                    .highlights_in(start..end)
                    .into_iter()
                    .max_by_key(|h| h.kind as u8);
                let bg = if let Some(h) = hl {
                    h.background(t)
                } else if s.code {
                    t.palette.surface_raised
                } else {
                    t.palette.bg
                };
                for piece in self.layout.pieces(i, start..end) {
                    let rect = Rect::new(origin.x + piece.x, y, piece.width, self.height);
                    if let Some(r) = rect.intersection(&bounds) {
                        let fg = ink(s.tone.map_or(t.palette.text, |tone| tone.color(t)), bg, t);
                        // The whole text is heard from the node around them, not in pieces.
                        let mut piece = Semantics::new(AccessRole::StaticText);
                        piece.states.hidden = true;
                        children.push(
                            // Fragment order is stable, so the id survives a relayout.
                            LayoutNode::new(
                                self.id.derived(self.fragments.len() as u32),
                                "Span",
                                WidgetRole::Text,
                                r,
                            )
                            .with_semantics(piece)
                            .with_interactive(false)
                            .with_contrast(fg, bg, false),
                        );
                    }
                    self.fragments.push(Fragment {
                        span,
                        bounds: rect,
                        inset: piece.inset(&style.range, style.padding),
                        bytes: piece.range,
                        alone: match piece.text {
                            Cow::Borrowed(_) => None,
                            Cow::Owned(text) => Some(text),
                        },
                    });
                }
            }
        }
        let text: String = self.spans.iter().map(|s| s.text.as_str()).collect();
        // A line that waits for its first words is nothing to hear about.
        let empty = text.trim().is_empty();
        let mut heard = Semantics::new(AccessRole::Document)
            .named(opening(&text))
            .with_text_value(text)
            .with_text_selection(self.editor.selection.range())
            .read_only(true);
        heard.states.hidden = empty;
        LayoutNode::new(self.id, "Selectable text", WidgetRole::Text, bounds)
            .with_semantics(heard)
            // Words that only a pointer selects are no target to aim at.
            .with_interactive(self.tab_index() >= 0)
            .with_tab_index(self.tab_index())
            .with_children(children)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let focused = ctx.is_focus_visible(self.id);
        let radii = CornerRadii::all(t.radii.xs);
        if focused {
            focus(c, self.bounds, radii, t);
        }
        c.push_clip(self.bounds);
        let lh = self.layout.lines[0].bounds.height;
        let selection = self.editor.selection.range();
        let origin = self.text_origin();
        let visible = c.current_clip();
        if ctx.is_focused(self.id) && !selection.is_empty() {
            let at = |byte: usize| {
                let line = self.layout.line_and_column(byte).0;
                let y = origin.y + line as f32 * self.height + (self.height - lh) * 0.5;
                Rect::new(origin.x + self.layout.x_for_byte(line, byte), y, 0., lh)
            };
            crate::input::marks::report(crate::input::marks::Marks {
                anchor: at(self.editor.selection.anchor),
                head: at(self.editor.selection.head),
                clip: visible,
                editable: false,
            });
        }
        for f in &self.fragments {
            let s = &self.spans[f.span];
            let r = f.bounds;
            if r.bottom() < visible.y || r.y > visible.bottom() {
                continue;
            }
            let y = r.center().y - lh * 0.5;
            let rect = Rect::new(r.x, y, r.width, lh);
            let bg = if self.pressed == Some(f.span) {
                p.press
            } else if self.hover == Some(f.span) {
                p.hover
            } else if s.code {
                p.surface_raised
            } else {
                p.bg
            };
            if s.code || self.hover == Some(f.span) || self.pressed == Some(f.span) {
                c.fill_rounded_rect(rect, radii, bg);
            }
            let mut fg = ink(s.tone.map_or(p.text, |tone| tone.color(t)), bg, t);
            let line = self.layout.line_and_column(f.bytes.start).0;
            let mut under = bg;
            for h in self.highlights_in(f.bytes.clone()) {
                let (hs, he) = (
                    h.range.start.max(f.bytes.start),
                    h.range.end.min(f.bytes.end),
                );
                if hs < he {
                    under = h.background(t);
                    for piece in self.layout.pieces(line, hs..he) {
                        let place = Rect::new(origin.x + piece.x, y, piece.width, lh);
                        c.fill_rounded_rect(place, radii, under);
                    }
                }
            }
            if under != bg {
                fg = ink(s.tone.map_or(p.text, |tone| tone.color(t)), under, t);
            }
            let start = selection.start.max(f.bytes.start);
            let end = selection.end.min(f.bytes.end);
            if start < end {
                for piece in self.layout.pieces(line, start..end) {
                    let place = Rect::new(origin.x + piece.x, y, piece.width, lh);
                    c.fill_rect(place, p.selected);
                }
                fg = ink(fg, p.selected, t);
            }
            c.draw_text(
                (f.alone.as_deref()).unwrap_or(&self.layout.text()[f.bytes.clone()]),
                Point::new(r.x + f.inset, y),
                self.layout.font_size,
                s.weight,
                fg,
            );
            if s.underline || s.link.is_some() {
                let active = focused && self.active == Some(f.span);
                let stroke = if active || self.pressed == Some(f.span) {
                    t.focus_width
                } else {
                    t.focus_width * 0.5
                };
                c.fill_rect(
                    Rect::new(rect.x, rect.bottom() - stroke, rect.width, stroke),
                    if active { p.focus } else { fg },
                );
            }
        }
        c.pop_clip();
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let handled = EventResponse::HANDLED_REPAINT;
        let ignored = EventResponse::IGNORED;
        // A screen reader moves the caret or marks a part. Nothing can be written here.
        let read = text_edit::receive(self.id, event, |edit| {
            let TextEdit::Select(range) = edit else {
                return false;
            };
            let place = |at| clamp_to_grapheme_boundary(self.editor.text(), at);
            self.editor.selection = Selection::new(place(range.start), place(range.end));
            true
        });
        if read.is_some() {
            return handled;
        }
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
            } if self.bounds.contains_half_open(pos) => {
                self.editor
                    .pointer_down(self.local(pos), 1, modifiers.shift, &self.layout);
                self.dragging = true;
                self.still = StillPress::at(pos);
                self.pressed = self.link_at(pos);
                self.active = self.pressed;
                EventResponse {
                    request_focus: true,
                    ..handled
                }
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count,
                modifiers,
            } if self.bounds.contains_half_open(pos) => {
                let at = self.local(pos);
                (self.editor).pointer_down(at, count, modifiers.shift, &self.layout);
                self.dragging = true;
                self.still = StillPress::at(pos);
                if let Some(i) = self.link_at(pos).filter(|_| ctx.compact && count == 2) {
                    // A finger that rests on a link means all of it.
                    let before = |n: usize| self.spans[..n].iter().map(|s| s.text.len()).sum();
                    let (anchor, head) = (before(i), before(i + 1));
                    self.editor.selection = Selection { anchor, head };
                    self.dragging = false;
                }
                self.pressed = None;
                self.active = None;
                EventResponse {
                    request_focus: true,
                    ..handled
                }
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.link_at(pos);
                if self.dragging && self.still.moved(pos) {
                    self.editor.pointer_drag(self.local(pos), &self.layout);
                    if !self.editor.selection.is_empty() {
                        self.pressed = None;
                    }
                }
                let cursor = if self.dragging || self.bounds.contains_half_open(pos) {
                    Some(if self.hover.is_some() && !self.dragging {
                        CursorIcon::Pointer
                    } else {
                        CursorIcon::Text
                    })
                } else {
                    None
                };
                EventResponse {
                    cursor,
                    handled: self.dragging,
                    needs_repaint: self.dragging || old != self.hover,
                    ..ignored
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.dragging => {
                if let Some(i) = self.pressed.filter(|_| {
                    self.pressed == self.link_at(pos) && self.editor.selection.is_empty()
                }) {
                    self.activated = self.spans[i].link;
                }
                if !self.editor.selection.is_empty() {
                    self.clipboard.offer_selection(self.editor.selected_text());
                }
                self.stop_drag();
                handled
            }
            Event::FocusLost => {
                self.stop_drag();
                self.active = None;
                self.hover = None;
                EventResponse {
                    needs_repaint: true,
                    ..ignored
                }
            }
            Event::FocusGained => {
                if self.active.is_none() {
                    self.visit(false);
                }
                EventResponse {
                    needs_repaint: true,
                    ..ignored
                }
            }
            Event::KeyDown {
                key, modifiers: m, ..
            } if ctx.is_focused(self.id) => {
                match key {
                    Key::Character(ch)
                        if crate::event::is_shortcut(m) && ch.eq_ignore_ascii_case(&'c') =>
                    {
                        let _ = self.editor.copy(&mut *self.clipboard);
                    }
                    Key::Character(ch)
                        if crate::event::is_shortcut(m) && ch.eq_ignore_ascii_case(&'a') =>
                    {
                        self.editor.apply(Edit::SelectAll, None);
                    }
                    Key::Enter | Key::Character(' ') if self.active.is_some() => {
                        self.activated = self.active.and_then(|i| self.spans[i].link);
                    }
                    Key::Tab => {
                        if !self.visit(m.shift) {
                            return ignored;
                        }
                    }
                    Key::ArrowLeft | Key::ArrowRight
                        if !m.shift && self.spans.iter().any(|s| s.link.is_some()) =>
                    {
                        if !self.visit(key == Key::ArrowLeft) {
                            return ignored;
                        }
                    }
                    Key::Escape => {
                        self.stop_drag();
                        self.active = None;
                        self.editor.selection = Selection::caret(0);
                        return EventResponse {
                            release_focus: true,
                            ..handled
                        };
                    }
                    _ => {
                        let Some(edit @ (Edit::Move(_) | Edit::Extend(_))) =
                            super::text_editor::command(key, m, true, 1)
                        else {
                            return ignored;
                        };
                        self.active = None;
                        self.editor.apply(edit, Some(&self.layout));
                        if self.ellipsis {
                            let end = self.visible_end();
                            self.editor.selection.head = self.editor.selection.head.min(end);
                            self.editor.selection.anchor = self.editor.selection.anchor.min(end);
                        }
                    }
                }
                handled
            }
            _ => ignored,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_highlights_are_found_in_the_order_given() {
        let mut text = RichText::new([TextSpan::new("abcdefghij")]);
        text.set_highlights([
            Highlight::new(6..8),
            Highlight::new(0..10),
            Highlight::new(1..2),
            Highlight::new(4..5),
        ]);
        let found: Vec<_> = text
            .highlights_in(4..7)
            .iter()
            .map(|h| h.range.clone())
            .collect();
        assert_eq!(found, [6..8, 0..10, 4..5]);
        assert!(text.highlights_in(10..10).is_empty());
    }
}
