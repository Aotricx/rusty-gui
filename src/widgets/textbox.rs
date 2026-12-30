//! Single-line accessible `TextBox` widget built strictly on `rusty-gui` design tokens.

use crate::color::Color;
use crate::event::{Event, EventResponse, Key, MouseButton, is_shortcut};
use crate::font::{self, FontWeight};
use crate::geometry::{Constraints, CornerRadii, Insets, Point, Rect, Size};
use crate::layout::{LayoutNode, WidgetRole};
use crate::overlay::{scrolled_height, uncovered};
use crate::paint::Canvas;
use crate::widget::{UiContext, Widget, WidgetId, keyboard_action};
use crate::widgets::blink::Blink;
use crate::widgets::icon::{IconName, square, symbol};
use crate::{AccessAction, AccessActionKind, AccessRole, Semantics};

use crate::Modifiers;
use crate::accessibility::text_edit::{self, TextEdit};
use crate::clipboard::{Clipboard, SystemClipboard};
use crate::input::{CursorIcon, Os, StillPress, TextKind};
use crate::spelling::{Passage, Spelling, Typed, fenced, underline};
use crate::text::{
    Affinity, Edit, EditorState, Selection, TextLayout, WrapMode, bidi, clamp_to_grapheme_boundary,
};
use std::{cell::RefCell, fmt, ops::Range, rc::Rc};

/// A rejected programmatic edit. The field, selection and undo history stay intact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// Editing is turned off.
    Disabled,
    /// An input method owns the selection.
    Composing,
    /// A reversed range, out-of-bounds offset, or split UTF-8 character or grapheme.
    InvalidBoundary,
    /// Control characters cannot be inserted into a single-line field.
    SingleLine,
}
impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Disabled => "Field is disabled",
            Self::Composing => "Text is still being composed",
            Self::InvalidBoundary => "Invalid text boundary",
            Self::SingleLine => "A single line cannot contain control characters",
        })
    }
}
impl std::error::Error for EditError {}

fn check_bytes(rope: &crate::collections::Rope, a: usize, b: usize) -> Result<(), EditError> {
    for at in [a, b] {
        if at > rope.len() || rope.clip_offset(at) != at {
            return Err(EditError::InvalidBoundary);
        }
        let point = rope.offset_to_point(at);
        let start = rope.line_start(point.row);
        // Include the newline to recognize a CRLF pair.
        let line = rope.text_in_range(start..rope.line_start(point.row + 1));
        if !crate::text::is_grapheme_boundary(&line, at - start) {
            return Err(EditError::InvalidBoundary);
        }
    }
    Ok(())
}

/// Single-line input with horizontal scrolling and grapheme-aware editing.
pub type TextBox = TextField<false>;

/// A text field clipboard shared by its clones. Set it with [TextBox::with_clipboard].
#[derive(Clone)]
pub struct SharedClipboard(Rc<RefCell<dyn Clipboard>>);

impl fmt::Debug for SharedClipboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Clipboard")
    }
}

impl Clipboard for SharedClipboard {
    fn read_text(&mut self) -> Result<Option<String>, crate::ClipboardError> {
        self.0.borrow_mut().read_text()
    }
    fn write_text(&mut self, text: &str) -> Result<(), crate::ClipboardError> {
        self.0.borrow_mut().write_text(text)
    }
    fn offer_selection(&mut self, text: &str) {
        self.0.borrow_mut().offer_selection(text);
    }
    fn read_selection(&mut self) -> Option<String> {
        self.0.borrow_mut().read_selection()
    }
}

/// Shared implementation of [`TextBox`] and [`super::TextEditor`].
#[derive(Debug, Clone)]
pub struct TextField<const MULTILINE: bool, C = SharedClipboard> {
    id: WidgetId,
    editor: EditorState,
    layout: Option<TextLayout>,
    clipboard: C,
    caret_width: f32,
    blink: Blink,
    scroll_x: f32,
    scroll_y: f32,
    /// Whether the view follows the caret. A field shows the start of its text until it is
    /// focused or edited.
    follows: bool,
    drag: Option<Point>,
    still: StillPress,
    submitted: bool,
    ime_started: bool,
    placeholder: String,
    label: Option<String>,
    kind: TextKind,
    spelling: Spelling,
    disabled: bool,
    error: bool,
    frameless: bool,
    hovered: bool,
    pub(super) embedded: bool,
    /// Whether Tab types a tab instead of moving on.
    tabs: bool,
    /// What stands for a line break of pasted text in one line.
    pub(super) joint: char,
    icon: Option<IconName>,
    weight: FontWeight,
    bounds: Rect,
    text_rect: Rect,
}

impl<const M: bool> Default for TextField<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const M: bool> TextField<M> {
    /// Creates an empty, enabled field with a fresh [`WidgetId`].
    #[must_use]
    pub fn new() -> Self {
        Self::using(SharedClipboard(Rc::new(RefCell::new(
            SystemClipboard::new(),
        ))))
    }

    /// Injects a clipboard backend. Clones share the same backend.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = SharedClipboard(Rc::new(RefCell::new(clipboard)));
        self
    }
}

impl<const M: bool, C: Clipboard> TextField<M, C> {
    // Embedded controls can own their clipboard directly and remain transferable.
    pub(super) fn using(clipboard: C) -> Self {
        Self {
            id: WidgetId::next(),
            editor: EditorState::new(M),
            layout: None,
            clipboard,
            caret_width: 0.,
            blink: Blink::default(),
            scroll_x: 0.,
            scroll_y: 0.,
            follows: false,
            drag: None,
            still: StillPress::default(),
            submitted: false,
            ime_started: false,
            placeholder: String::new(),
            label: None,
            kind: if M { TextKind::Prose } else { TextKind::Plain },
            spelling: Spelling::default(),
            disabled: false,
            error: false,
            frameless: false,
            hovered: false,
            embedded: false,
            tabs: false,
            joint: ' ',
            icon: None,
            weight: FontWeight::Regular,
            bounds: Rect::ZERO,
            text_rect: Rect::ZERO,
        }
    }

    /// Assigns an explicit [`WidgetId`] (useful for deterministic tests and fixtures).
    #[must_use]
    pub fn with_id(mut self, id: WidgetId) -> Self {
        self.id = id;
        self
    }

    /// Lets Tab type a tab character instead of moving on. Shift+Tab still leaves the field, which
    /// people who use only the keyboard have to know, so say it beside the field.
    #[must_use]
    pub fn with_tab_characters(mut self, tabs: bool) -> Self {
        self.tabs = tabs;
        self
    }

    /// Initializes the document with the caret at the end.
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.reset(value.into());
        self
    }

    fn reset(&mut self, value: String) {
        self.ime_started = false;
        self.stop_drag();
        self.editor = if M {
            EditorState::multiline(value)
        } else {
            EditorState::single_line(sanitize_single_line(&value))
        };
        self.scroll_x = 0.;
        self.scroll_y = 0.;
        self.follows = false;
        self.blink.restart();
        if let Some(layout) = &self.layout {
            self.reflow(layout.font_size);
        }
    }

    /// Sets the placeholder text displayed when the input value is empty.
    #[must_use]
    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = sanitize_single_line(&placeholder.into());
        self
    }

    /// Sets the weight of the words, as for a title written in place.
    #[must_use]
    pub fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self.layout = None;
        self
    }

    /// Draws a quiet symbol before the words, inside the frame: the magnifier of a field that
    /// searches. It stands where the one of [`SearchField`](super::SearchField) does. A frameless
    /// field shows none.
    #[must_use]
    pub fn with_leading_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Replaces the placeholder shown while the value is empty.
    pub fn set_placeholder(&mut self, placeholder: impl Into<String>) {
        self.placeholder = sanitize_single_line(&placeholder.into());
    }

    /// Enables the frameless, embedded presentation: no fill, border, focus ring or inner
    /// padding, so the field reads as plain editable text inside a host surface (a composer
    /// card, a chat bubble, an inline rename). The caret, selection and IME behave as usual;
    /// focus is shown by the blinking caret alone. Contrast is audited against
    /// `palette.surface`, so host the field on a surface-step background.
    #[must_use]
    pub fn with_frameless(mut self, frameless: bool) -> Self {
        self.frameless = frameless;
        self
    }

    /// Leaves out the fill, the border and the focus ring but keeps the room around the words, for
    /// a field in a frame that its host draws around it and the buttons beside it. Contrast is
    /// audited against `palette.surface`.
    #[must_use]
    pub fn with_shared_frame(mut self, shared: bool) -> Self {
        self.embedded = shared;
        self
    }

    /// Switches between the framed and frameless presentation; see [`Self::with_frameless`].
    pub fn set_frameless(&mut self, frameless: bool) {
        self.frameless = frameless;
        self.layout = None;
    }

    /// Returns `true` in the frameless, embedded presentation.
    #[must_use]
    pub fn is_frameless(&self) -> bool {
        self.frameless
    }

    /// Height of the laid-out text content (all wrapped lines, without padding). Use it to
    /// grow a frameless editor with its text up to a host-chosen maximum.
    #[must_use]
    pub fn content_height(&self) -> f32 {
        self.layout.as_ref().map_or(0.0, |l| l.size.height)
    }

    /// Sets an accessible debug label reported in [`LayoutNode::label`].
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Says what is typed here, by which the keyboard of a phone chooses its keys and corrections.
    /// Without it a field of one line takes [`TextKind::Plain`] and one of several lines
    /// [`TextKind::Prose`].
    #[must_use]
    pub fn with_kind(mut self, kind: TextKind) -> Self {
        self.set_kind(kind);
        self
    }

    /// Changes what is typed here, see [`with_kind`](Self::with_kind).
    pub fn set_kind(&mut self, kind: TextKind) {
        self.kind = kind;
    }

    /// Sets whether this field is disabled (ignores pointer and keyboard input).
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.set_disabled(disabled);
        self
    }

    /// Sets whether this field displays its invalid / error state.
    #[must_use]
    pub fn with_error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    // Unlike a local revision, this also distinguishes replacement documents.
    pub(super) fn completion_version(&self) -> u64 {
        self.editor.buffer.version
    }

    pub(super) fn replace_completion(&mut self, range: Range<usize>, text: &str) {
        self.stop_drag();
        self.editor
            .apply(Edit::Replace(range, text.to_owned()), None);
        if let Some(layout) = &self.layout {
            self.reflow(layout.font_size);
        }
        self.blink.restart();
        self.reveal();
    }

    pub(super) fn revision(&self) -> u64 {
        self.editor.buffer.revision()
    }

    /// Returns the current text value.
    #[must_use]
    pub fn value(&self) -> &str {
        self.editor.text()
    }

    /// Replaces the document, clearing history and clamping the previous caret.
    pub fn set_value(&mut self, value: impl Into<String>) {
        let (caret, follows) = (self.caret(), self.follows);
        self.reset(value.into());
        self.set_caret(caret);
        if !follows {
            self.follows = false;
            self.scroll_x = 0.;
            self.scroll_y = 0.;
        }
    }

    /// Takes the place of `earlier` on a screen that built its widgets again: the same
    /// [`WidgetId`], and with the same text also its caret, selection, undo history, scroll offset
    /// and open input method composition. When the owner changed the text meanwhile, the caret
    /// stays at its character index, as after [`Self::set_value`]. Placeholder, label and state
    /// flags are those of `self`. Returns whether the text was the same.
    pub fn resume_from(&mut self, earlier: &Self) -> bool {
        self.id = earlier.id;
        self.hovered = earlier.hovered;
        let same = self.value() == earlier.value();
        if same {
            self.editor = earlier.editor.clone();
            self.ime_started = earlier.ime_started;
            self.blink = earlier.blink;
            (self.drag, self.still) = (earlier.drag, earlier.still);
            self.spelling = earlier.spelling.clone();
        } else {
            self.reset_caret(earlier.caret());
        }
        self.layout = None;
        self.caret_width = earlier.caret_width;
        self.text_rect = earlier.text_rect;
        self.bounds = earlier.bounds;
        if let Some(layout) = &earlier.layout {
            self.reflow(layout.font_size);
        }
        self.follows = earlier.follows;
        if same {
            (self.scroll_x, self.scroll_y) = (earlier.scroll_x, earlier.scroll_y);
        } else if self.follows {
            self.reveal();
        }
        if self.disabled {
            self.set_disabled(true);
        }
        same
    }

    fn reset_caret(&mut self, char_index: usize) {
        self.set_caret(char_index);
        self.follows = false;
    }

    /// Directional (anchor, head) UTF-8 byte offsets, or None for a collapsed caret.
    #[must_use]
    pub fn selection(&self) -> Option<(usize, usize)> {
        let s = self.editor.selection;
        (!s.is_empty()).then_some((s.anchor, s.head))
    }

    fn check_edit(&self) -> Result<(), EditError> {
        if self.disabled {
            return Err(EditError::Disabled);
        }
        if self.ime_started || self.composition().is_some() {
            return Err(EditError::Composing);
        }
        Ok(())
    }

    fn place_selection(&mut self, selection: Selection) {
        self.stop_drag();
        self.editor.history.break_coalescing();
        self.editor.selection = selection;
        self.editor.affinity = Affinity::Downstream;
        self.editor.preferred_x = None;
        self.blink.restart();
        self.follows = true;
        self.reveal();
    }

    /// Selects whole graphemes using directional UTF-8 byte offsets. Equal offsets
    /// put the caret there. Unlike [Self::set_caret], invalid positions are rejected.
    pub fn select_bytes(&mut self, anchor: usize, head: usize) -> Result<(), EditError> {
        self.check_edit()?;
        check_bytes(self.editor.buffer.rope(), anchor, head)?;
        self.place_selection(Selection::new(anchor, head));
        Ok(())
    }

    /// Replaces a half-open UTF-8 byte range in one undo step. The absolute
    /// (anchor, head) byte offsets refer to the resulting text, including on redo.
    /// Both ranges must respect grapheme boundaries. Does not submit the field.
    pub fn replace_bytes(
        &mut self,
        range: Range<usize>,
        text: &str,
        selection: (usize, usize),
    ) -> Result<(), EditError> {
        self.check_edit()?;
        if !M && text.chars().any(char::is_control) {
            return Err(EditError::SingleLine);
        }
        if range.start > range.end {
            return Err(EditError::InvalidBoundary);
        }
        // Validate the joined graphemes on a persistent copy before changing the field.
        let mut result = self.editor.buffer.rope().clone();
        check_bytes(&result, range.start, range.end)?;
        result.replace(range.clone(), text);
        let (anchor, head) = selection;
        check_bytes(&result, anchor, head)?;
        let after = Selection::new(anchor, head);
        let offset = range.start;
        let removed = self.editor.buffer.replace_range(range, text);
        if removed != text {
            self.editor.history.push_at(
                crate::text::Transaction {
                    offset,
                    removed,
                    inserted: text.into(),
                    selection_before: self.editor.selection,
                    selection_after: after,
                    kind: crate::text::EditKind::Replace,
                },
                self.editor.affinity,
                Affinity::Downstream,
            );
            if let Some(layout) = &self.layout {
                self.reflow(layout.font_size);
            }
        }
        self.place_selection(after);
        Ok(())
    }

    /// Whether an Undo button can restore the last edit right now.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.check_edit().is_ok() && self.editor.history.can_undo()
    }

    /// Whether a Redo button can restore the last undone edit right now.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.check_edit().is_ok() && self.editor.history.can_redo()
    }

    /// Undoes an edit from the same history as the keyboard shortcut. Returns
    /// false for an empty history, a disabled field or an active composition.
    pub fn undo(&mut self) -> bool {
        self.history_edit(Edit::Undo)
    }

    /// Redoes an edit undone by the keyboard or [Self::undo]. Returns false
    /// if unavailable, as for [Self::undo].
    pub fn redo(&mut self) -> bool {
        self.history_edit(Edit::Redo)
    }

    fn history_edit(&mut self, edit: Edit) -> bool {
        if self.check_edit().is_err() || !self.editor.apply(edit, None) {
            return false;
        }
        self.stop_drag();
        if let Some(layout) = &self.layout {
            self.reflow(layout.font_size);
        }
        self.follows = true;
        self.blink.restart();
        self.reveal();
        true
    }

    /// Returns the selected slice, in document order.
    #[must_use]
    pub fn selected_text(&self) -> &str {
        self.editor.selected_text()
    }

    /// Selects the full document.
    pub fn select_all(&mut self) {
        self.editor.apply(Edit::SelectAll, None);
        self.reveal();
    }

    /// Collapses a selection at its moving end.
    pub fn clear_selection(&mut self) {
        self.editor.finish_preedit();
        self.editor.history.break_coalescing();
        self.editor.selection = Selection::caret(self.editor.selection.head);
        self.editor.preferred_x = None;
        self.reveal();
    }

    /// Returns the placeholder text.
    #[must_use]
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Returns `true` if the field is disabled.
    #[must_use]
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Updates the disabled state.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        if disabled {
            self.cancel_preedit();
            self.hovered = false;
            self.stop_drag();
        }
    }

    /// Whether the person pressed Enter in this one-line field since the last call. A form does
    /// then what its button does.
    #[must_use]
    pub fn was_submitted(&mut self) -> bool {
        std::mem::take(&mut self.submitted)
    }

    /// Returns `true` if the field is currently in its error state.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.error
    }

    /// Updates the error state.
    pub fn set_error(&mut self, error: bool) {
        self.error = error;
    }

    /// Returns `true` while the pointer is hovering over this control.
    #[must_use]
    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Returns `true` while the primary pointer button is pressed inside this control.
    #[must_use]
    pub fn is_pressed(&self) -> bool {
        self.drag.is_some()
    }

    /// Returns the current caret position as a character index (`0..=chars`).
    #[must_use]
    pub fn caret(&self) -> usize {
        self.value()[..self.editor.selection.head].chars().count()
    }

    /// Sets the character index, snapping back to a grapheme boundary.
    pub fn set_caret(&mut self, char_index: usize) {
        let byte = self
            .value()
            .char_indices()
            .nth(char_index)
            .map_or(self.value().len(), |(i, _)| i);
        self.editor.selection = Selection::caret(clamp_to_grapheme_boundary(self.value(), byte));
        self.editor.affinity = Affinity::Downstream;
        self.clear_selection();
    }

    /// Vertical viewport offset in logical pixels.
    #[must_use]
    pub fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    /// Returns the current horizontal scroll offset in logical pixels.
    #[must_use]
    pub fn scroll_x(&self) -> f32 {
        self.scroll_x
    }

    /// Returns the last laid-out outer border-box rectangle.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Returns the last laid-out inner text clipping rectangle.
    #[must_use]
    pub fn text_rect(&self) -> Rect {
        self.text_rect
    }

    /// Where the caret goes, without handing the document to the input method.
    fn caret_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.disabled || !ctx.is_focused(self.id) || self.text_rect.is_empty() {
            return None;
        }
        let layout = self.layout.as_ref()?;
        let origin = self.origin(layout);
        let mut caret = layout.caret_rect(self.editor.caret_position(), self.caret_width);
        caret.x = (origin.x + caret.x).min(self.text_rect.right() - caret.width);
        caret.y += origin.y;
        Some(caret)
    }

    fn show_error_indicator(&self) -> bool {
        self.error && !self.disabled
    }

    fn error_icon_size(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s4
    }

    fn compute_padding(&self, ctx: &UiContext<'_>) -> Insets {
        if self.frameless {
            return Insets::ZERO;
        }
        let s = &ctx.theme.spacing;
        let pad_v = if ctx.compact { s.s2 } else { s.s1_5 };
        let pad_right = if self.show_error_indicator() {
            s.s3 + self.error_icon_size(ctx) + s.s2
        } else {
            s.s3
        };
        Insets {
            top: pad_v,
            right: pad_right,
            bottom: pad_v,
            left: match self.icon {
                Some(_) => s.s1 + (ctx.control_height() + s.s4) * 0.5 + s.s2,
                None => s.s3,
            },
        }
    }

    fn fill_color(&self, ctx: &UiContext<'_>) -> Color {
        let p = &ctx.theme.palette;
        if self.frameless || self.embedded {
            p.surface
        } else if self.disabled {
            p.bg
        } else {
            p.surface_sunken
        }
    }

    fn border_style(&self, ctx: &UiContext<'_>) -> (Color, f32) {
        let p = &ctx.theme.palette;
        let focused = ctx.is_focused(self.id) && !self.disabled;
        if self.disabled {
            (p.border_subtle, ctx.theme.border_width())
        } else if self.error {
            (p.danger, ctx.theme.input_border_width())
        } else if focused {
            (p.focus, ctx.theme.input_border_width())
        } else {
            (
                p.field_border(self.is_pressed() || self.hovered),
                ctx.theme.border_width(),
            )
        }
    }

    fn text_color(&self, ctx: &UiContext<'_>) -> Color {
        let p = &ctx.theme.palette;
        if self.disabled || self.value().is_empty() {
            p.muted
        } else {
            p.text
        }
    }

    pub(super) fn height_at_width(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let padding = self.compute_padding(ctx);
        let available = (width - padding.left - padding.right).max(0.);
        let size = super::copy_size(ctx);
        let caret = ctx.theme.focus_width * 0.75;
        if let Some(layout) = &self.layout {
            if self.text_rect.width == available
                && self.caret_width == caret
                && layout.font_size == size
                && !layout.is_outdated()
            {
                return layout.size.height;
            }
        }
        TextLayout::wrapped(self.value(), size, self.weight, (available - caret).max(0.))
            .size
            .height
    }
    fn reflow(&mut self, size: f32) {
        let width = self.line_width();
        let limit = M.then_some(width);
        let wrap = if M { WrapMode::Word } else { WrapMode::None };
        let weight = self.weight;
        let layout = self
            .layout
            .get_or_insert_with(|| TextLayout::single_line("", size, weight));
        layout.update(&self.editor.buffer, size, weight, wrap, limit);
        layout.begin_from(bidi::direction(&self.placeholder));
        layout.align_to(width);
    }

    /// The room for text beside the caret.
    fn line_width(&self) -> f32 {
        (self.text_rect.width - self.caret_width).max(0.)
    }

    /// How far a single line can be scrolled. It is at zero where the text begins, so a text from
    /// right to left scrolls to the other side.
    fn scroll_limits(&self, layout: &TextLayout) -> (f32, f32) {
        let over = (layout.size.width + self.caret_width - self.text_rect.width).max(0.);
        if layout.line_direction(0).is_rtl() {
            (-over, 0.)
        } else {
            (0., over)
        }
    }

    /// A text area's placeholder on as many lines as it needs, or `None` when one line does or
    /// the area has room for only one.
    fn wrapped_placeholder(&self, layout: &TextLayout) -> Option<TextLayout> {
        if !M || self.text_rect.height < 2. * layout.size.height {
            return None;
        }
        let width = self.line_width();
        let (size, weight) = (layout.font_size, layout.weight);
        let mut hint = TextLayout::wrapped(&self.placeholder, size, weight, width);
        hint.align_to(width);
        (hint.lines.len() > 1).then_some(hint)
    }

    /// How far text of several lines scrolls.
    fn room(&self, layout: &TextLayout) -> f32 {
        let (text, r) = (layout.size.height, self.text_rect);
        if self.frameless && text < r.height {
            return 0.;
        }
        (scrolled_height(text, r) - r.height).max(0.)
    }

    fn reveal(&mut self) {
        let Some(layout) = &self.layout else { return };
        self.follows = true;
        let caret = layout.caret_rect(self.editor.caret_position(), self.caret_width);
        let (start, extent, available, limits) = if M {
            let available = uncovered(self.text_rect).height;
            (caret.y, caret.height, available, (0., self.room(layout)))
        } else {
            let limits = self.scroll_limits(layout);
            (caret.x, caret.width, self.text_rect.width, limits)
        };
        let scroll = if M {
            &mut self.scroll_y
        } else {
            &mut self.scroll_x
        };
        *scroll = scroll
            .min(start)
            .max(start + extent - available)
            .clamp(limits.0, limits.1);
    }

    fn origin(&self, layout: &TextLayout) -> Point {
        let r = self.text_rect;
        Point::new(
            r.x - self.scroll_x,
            if M && self.frameless && layout.size.height < r.height {
                // Short embedded text sits centered in its minimum-height target.
                r.center().y - layout.size.height * 0.5
            } else if M {
                r.y - self.scroll_y
            } else {
                r.center().y - layout.size.height * 0.5
            },
        )
    }

    /// Returns the active marked text and relative UTF-8 selection.
    pub fn composition(&self) -> Option<&crate::text::Composition> {
        self.editor.composition.as_ref()
    }

    /// Who goes elsewhere in the middle of a word keeps it.
    fn settle_preedit(&mut self) {
        self.ime_started = false;
        if self.composition().is_some() {
            self.editor.finish_preedit();
            if let Some(l) = &self.layout {
                self.reflow(l.font_size);
            }
        }
    }

    fn cancel_preedit(&mut self) {
        self.ime_started = false;
        if self.composition().is_some() {
            self.editor.cancel_composition();
            if let Some(l) = &self.layout {
                self.reflow(l.font_size);
            }
            self.reveal();
        }
    }

    /// Returns `true` when the text caret is currently painted (focused, visible blink phase or reduced motion).
    #[must_use]
    pub fn is_caret_visible(&self, ctx: &UiContext<'_>) -> bool {
        !self.disabled
            && ctx.is_focused(self.id)
            && (self.editor.selection.is_empty() || self.composition().is_some())
            && (ctx.theme.motion.reduced || self.blink.shown())
    }

    fn wants_blink(&self, focused: bool, ctx: &UiContext<'_>) -> bool {
        focused
            && !self.disabled
            && !ctx.theme.motion.reduced
            && (self.editor.selection.is_empty() || self.composition().is_some())
    }

    fn wants_tick(&self, focused: bool, ctx: &UiContext<'_>) -> bool {
        self.needs_drag_tick() || self.wants_blink(focused, ctx) || self.awaits_words(focused)
    }

    /// Whether the checker has not answered for the text that was typed.
    fn awaits_words(&self, focused: bool) -> bool {
        focused && self.checks_words() && self.spelling.waits(self.editor.buffer.version)
    }

    fn checks_words(&self) -> bool {
        matches!(self.kind, TextKind::Prose | TextKind::Message) && !self.disabled
    }

    /// Lets the words in view be checked.
    fn check_words(&mut self, focused: bool) {
        if !self.checks_words() {
            self.spelling = Spelling::default();
            return;
        }
        let Some(layout) = &self.layout else { return };
        let top = self.text_rect.y - self.origin(layout).y;
        let seen = &layout.lines[layout.visible_lines(top, top + self.text_rect.height)];
        let Some((first, last)) = seen.first().zip(seen.last()) else {
            return;
        };
        let (first, last) = (first.range.start, last.range.end);
        let buffer = &self.editor.buffer;
        let selection = self.editor.selection;
        let marked = self.composition().map(|c| c.range.end);
        let now = Typed {
            caret: marked.or(selection.is_empty().then_some(selection.head)),
            view: first..last,
            ..Typed::of(buffer)
        };
        let (from, to) = (buffer.row_of(first), buffer.row_of(last));
        self.spelling.follow(self.id, focused, now, || {
            let text = buffer.as_str();
            let mut code = M && fenced(text, buffer.line_start(from));
            let mut passages = Vec::new();
            for row in from..=to {
                let start = buffer.line_start(row);
                let line = &text[start..buffer.line_end(row)];
                if M && line.trim_start().starts_with("```") {
                    code = !code;
                } else if !code {
                    let (text, skip) = (line.into(), Vec::new());
                    passages.push(Passage { start, text, skip });
                }
            }
            passages
        });
    }

    /// Where `range` shows in the window, cut to the part in view.
    fn places(&self, layout: &TextLayout, range: &Range<usize>) -> Vec<Rect> {
        let origin = self.origin(layout);
        let r = self.text_rect;
        let visible = layout.visible_lines(r.y - origin.y, r.bottom() - origin.y);
        let selection = Selection::new(range.start, range.end);
        let rects = layout.selection_on_lines(selection, visible).into_iter();
        let moved = rects.map(|b| Rect::new(origin.x + b.x, origin.y + b.y, b.width, b.height));
        moved.filter_map(|b| b.intersection(&r)).collect()
    }

    fn needs_drag_tick(&self) -> bool {
        let (Some(pos), Some(layout), false) = (self.drag, &self.layout, self.still.rests()) else {
            return false;
        };
        let r = self.text_rect;
        if M {
            (pos.y < r.y && self.scroll_y > 0.)
                || (pos.y > r.bottom() && self.scroll_y < self.room(layout))
        } else {
            let (first, last) = self.scroll_limits(layout);
            (pos.x < r.x && self.scroll_x > first) || (pos.x > r.right() && self.scroll_x < last)
        }
    }

    /// Marked text can be pasted with a middle click where that is the habit.
    fn offer_selection(&mut self) {
        if !self.editor.selection.is_empty() {
            let text = self.editor.selected_text();
            self.clipboard.offer_selection(text);
        }
    }

    fn stop_drag(&mut self) {
        self.drag = None;
        self.editor.pointer_up();
    }

    fn extend_drag(&mut self, pos: Point, step: f32) {
        let Some(layout) = &self.layout else { return };
        // Scroll in pixels before hit testing. A tiny per-frame delta may never
        // cross the midpoint of a wide glyph if each tick snaps to the caret.
        let r = self.text_rect;
        let limits = self.scroll_limits(layout);
        let (pointer, start, end, limits, offset) = if M {
            let over = self.room(layout);
            (pos.y, r.y, r.bottom(), (0., over), &mut self.scroll_y)
        } else {
            (pos.x, r.x, r.right(), limits, &mut self.scroll_x)
        };
        let distance = pointer - pointer.clamp(start, end);
        *offset = (*offset + distance.clamp(-step, step)).clamp(limits.0, limits.1);
        let origin = self.origin(layout);
        let point = Point::new(
            pos.x.clamp(r.x, r.right()) - origin.x,
            pos.y.clamp(r.y, r.bottom()) - origin.y,
        );
        self.editor.pointer_drag(point, layout);
        if distance == 0. {
            self.reveal();
        }
    }

    fn key(&mut self, key: Key, m: Modifiers) -> bool {
        let (key, m) = super::text_editor::older_key(key, m, Os::current());
        if is_shortcut(m) {
            if let Key::Character(c) = key {
                match c.to_ascii_lowercase() {
                    'a' => {
                        self.editor.apply(Edit::SelectAll, None);
                    }
                    'z' => {
                        self.editor
                            .apply(if m.shift { Edit::Redo } else { Edit::Undo }, None);
                    }
                    'c' => {
                        let _ = self.editor.copy(&mut self.clipboard);
                    }
                    'x' => {
                        let _ = self.editor.cut(&mut self.clipboard);
                    }
                    'v' => {
                        if let Ok(Some(text)) = self.clipboard.read_text() {
                            let value = if M { text } else { one_line(&text, self.joint) };
                            if !value.is_empty() {
                                self.editor.paste_text(&value);
                            }
                        }
                    }
                    _ => return false,
                }
                return true;
            }
        }
        let page = self.layout.as_ref().map_or(1, |l| {
            (self.text_rect.height / font::line_height(l.font_size)) as usize
        });
        let edit = if key == Key::Tab && M && self.tabs && !(m.shift || m.ctrl || m.meta) {
            Some(Edit::Insert("\t".into()))
        } else {
            super::text_editor::command(key, m, M, page)
        };
        let Some(edit) = edit else {
            return false;
        };
        self.editor.apply(edit, self.layout.as_ref());
        true
    }

    /// Selected bytes, in document order.
    pub(super) fn selected_range(&self) -> Range<usize> {
        self.editor.selection.range()
    }

    /// Applies an edit from assistive technology with the commands typing uses.
    fn accessible_edit(&mut self, edit: TextEdit) -> bool {
        let clean = |text: String| {
            if M { text } else { sanitize_single_line(&text) }
        };
        self.stop_drag();
        match edit {
            TextEdit::Select(range) => {
                self.editor.finish_preedit();
                let place = |at| clamp_to_grapheme_boundary(self.editor.text(), at);
                let (start, end) = (place(range.start), place(range.end));
                self.editor.history.break_coalescing();
                self.editor.selection = Selection::new(start, end);
                self.editor.affinity = Affinity::Downstream;
                self.editor.preferred_x = None;
            }
            TextEdit::Insert(text) => {
                let asked = !text.is_empty();
                let value = clean(text);
                if self.composition().is_some() {
                    self.editor.commit_composition(&value);
                } else if !value.is_empty() {
                    self.editor.apply(Edit::Insert(value), None);
                } else if asked {
                    return false;
                } else if !self.editor.selection.is_empty() {
                    self.editor.apply(Edit::DeleteBackward, None);
                }
            }
            TextEdit::Replace(text) => {
                let value = clean(text);
                self.editor.finish_preedit();
                let (len, end) = (self.value().len(), value.len());
                if self.value() != value {
                    self.editor.apply(Edit::Replace(0..len, value), None);
                }
                self.editor.selection = Selection::caret(end);
            }
        }
        true
    }

    fn paint_error_indicator(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let size = self.error_icon_size(ctx);
        if self.bounds.width < size + t.spacing.s3 * 2.0 {
            return;
        }
        let cx = self.bounds.right() - t.spacing.s3 - size * 0.5;
        let cy = self.bounds.center().y;
        let r = size * 0.5;
        let ring = Rect::new(cx - r, cy - r, size, size);
        let stroke = (t.focus_width * 0.75).max(1.0);
        let color = t.palette.danger;

        canvas.stroke_rounded_rect(ring, CornerRadii::all(t.radii.pill), stroke, color);
        canvas.draw_line(
            Point::new(cx, cy - r * 0.475),
            Point::new(cx, cy + r * 0.075),
            stroke,
            color,
        );
        canvas.fill_circle(Point::new(cx, cy + r * 0.45), stroke * 0.6, color);
    }
}

/// Draws a line with the spaces that hang at its end.
fn draw_line(c: &mut Canvas<'_>, layout: &TextLayout, line: usize, at: Point, color: Color) {
    if layout.is_mixed(line) {
        return c.draw_text_line(layout, line, at, color);
    }
    let text = &layout.text()[layout.lines[line].range.clone()];
    c.draw_text(text, at, layout.font_size, layout.weight, color);
}

impl<const M: bool, C: Clipboard> Widget for TextField<M, C> {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target != self.id || self.disabled {
            return EventResponse::IGNORED;
        }
        keyboard_action(self, target, action, ctx)
    }

    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        let desired_w = ctx.theme.spacing.s8 * 8.0;
        if self.frameless {
            // Plain text: as tall as the wrapped content, one line at least.
            let size = super::copy_size(ctx);
            let width = if constraints.max_width.is_finite() {
                constraints.max_width
            } else {
                desired_w
            };
            let height = if M {
                self.height_at_width(width, ctx)
            } else {
                font::line_height(size)
            };
            // Never below the minimum pointer target (24px desktop, 44px compact).
            let target = if ctx.compact {
                ctx.theme.control_heights.touch
            } else {
                ctx.theme.control_heights.xs
            };
            return constraints.constrain(Size::new(width, height.max(target)));
        }
        let desired_h = if M {
            ctx.control_height() * 4.
        } else {
            ctx.control_height()
        };
        constraints.constrain(Size::new(desired_w, desired_h))
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let padding = self.compute_padding(ctx);
        let rect = bounds.inset(padding);
        let caret_width = ctx.theme.focus_width * 0.75;
        let changed = caret_width != self.caret_width
            || rect.size() != self.text_rect.size()
            || self
                .layout
                .as_ref()
                .is_none_or(|l| l.is_outdated() || l.font_size != super::copy_size(ctx));
        self.text_rect = rect;
        self.caret_width = caret_width;
        if changed {
            self.reflow(super::copy_size(ctx));
        }
        let entered = !self.follows && ctx.is_focused(self.id);
        if entered || (changed && self.follows) {
            self.reveal();
        }
        self.check_words(ctx.is_focused(self.id));
        let kind = if M { "TextEditor" } else { "TextBox" };
        let node_label = self
            .label
            .as_ref()
            .map_or_else(|| kind.to_owned(), |name| format!("{kind}({name})"));

        let name = self
            .label
            .clone()
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| (if M { "Text editor" } else { "Text field" }).to_owned());
        let semantics = Semantics::new(if M {
            AccessRole::MultilineTextBox
        } else {
            AccessRole::TextBox
        })
        .named(name)
        .with_text_value(self.value())
        .with_text_selection(self.selected_range())
        .disabled(self.disabled)
        .invalid(self.error);
        let words = self.layout.as_ref().map(|layout| {
            let places = |range: &_| self.places(layout, range);
            self.spelling
                .told(Point::new(bounds.x, bounds.y), ctx.theme, places)
        });
        let semantics = semantics
            .with_placeholder(self.placeholder.clone())
            .with_misspelled(words.unwrap_or_default());
        let selected = self.selected_range();
        let here = |w: &Range<usize>| w.start <= selected.start && selected.end <= w.end;
        let has_menu = !self.disabled && self.spelling.shown().any(here);
        let semantics = if has_menu {
            semantics.adding_action(AccessActionKind::ShowMenu, true)
        } else {
            semantics
        };
        LayoutNode::new(self.id, node_label, WidgetRole::Control, bounds)
            .with_semantics(semantics)
            .with_padding(padding)
            .with_content_bounds(self.text_rect)
            .with_interactive(!self.disabled)
            .with_contrast(self.text_color(ctx), self.fill_color(ctx), false)
    }

    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.bounds.is_empty() {
            return;
        }
        let t = ctx.theme;
        let radii = CornerRadii::all(if M { t.radii.md } else { t.radii.control() });

        if !self.frameless && !self.embedded {
            if ctx.is_focus_visible(self.id) && !self.disabled {
                canvas.draw_focus_ring(
                    self.bounds,
                    radii,
                    t.focus_width,
                    t.focus_offset,
                    t.palette.focus,
                );
            }

            let fill = self.fill_color(ctx);
            let (border_color, border_width) = self.border_style(ctx);
            canvas.fill_rounded_rect(self.bounds, radii, fill);
            canvas.stroke_rounded_rect(self.bounds, radii, border_width, border_color);
        }

        if !self.frameless && self.show_error_indicator() {
            self.paint_error_indicator(canvas, ctx);
        }
        if let Some(icon) = self.icon.filter(|_| !self.frameless) {
            let (side, s) = (ctx.control_height(), t.spacing);
            let place = Rect::new(self.bounds.x + s.s1, self.bounds.y, side, side);
            symbol(canvas, square(place, s.s4), icon, t.palette.muted, ctx);
        }

        let Some(layout) = &self.layout else { return };
        let origin = self.origin(layout);
        let offset = |r: Rect| Rect::new(origin.x + r.x, origin.y + r.y, r.width, r.height);
        let visible = layout.visible_lines(
            self.text_rect.y - origin.y,
            self.text_rect.bottom() - origin.y,
        );
        canvas.push_clip(self.text_rect);
        if !self.disabled {
            for rect in layout.selection_on_lines(self.editor.selection, visible.clone()) {
                canvas.fill_rect(offset(rect), t.palette.selected);
            }
            if ctx.is_focused(self.id) {
                layout.mark(self.editor.selection, origin, self.text_rect, true);
            }
        }
        if self.value().is_empty() {
            let color = self.text_color(ctx);
            let (size, weight) = (layout.font_size, layout.weight);
            match self.wrapped_placeholder(layout) {
                Some(hint) => {
                    for (i, line) in hint.lines.iter().enumerate() {
                        let at = Point::new(origin.x, origin.y + line.bounds.y);
                        draw_line(canvas, &hint, i, at, color);
                    }
                }
                // One that is too long ends with an ellipsis, not in the middle of a letter.
                None if font::measure_text(&self.placeholder, size, weight).width
                    > self.text_rect.width =>
                {
                    let row = Rect::new(
                        origin.x,
                        origin.y,
                        self.text_rect.width,
                        font::line_height(size),
                    );
                    super::line_label(canvas, row, &self.placeholder, size, weight, color, false);
                }
                None => {
                    let mut at = origin;
                    if bidi::direction(&self.placeholder).is_rtl() {
                        let width = font::measure_text(&self.placeholder, size, weight).width;
                        at.x += self.line_width() - width;
                    }
                    canvas.draw_text(&self.placeholder, at, size, weight, color);
                }
            }
        } else {
            for i in visible.clone() {
                let line = &layout.lines[i];
                let at = Point::new(origin.x, origin.y + line.bounds.y);
                draw_line(canvas, layout, i, at, self.text_color(ctx));
            }
        }
        if !self.disabled {
            for range in self.spelling.shown() {
                let word = Selection::new(range.start, range.end);
                for rect in layout.selection_on_lines(word, visible.clone()) {
                    underline(canvas, offset(rect), t);
                }
            }
        }
        if let Some(mark) = self.composition() {
            for rect in
                layout.selection_on_lines(Selection::new(mark.range.start, mark.range.end), visible)
            {
                let r = offset(rect);
                let height = t.focus_width * 0.5;
                canvas.fill_rect(
                    Rect::new(r.x, r.bottom() - height, r.width, height),
                    t.palette.text,
                );
            }
        }
        if self.is_caret_visible(ctx) {
            if let Some(caret) = self.caret_rect(ctx) {
                canvas.fill_rect(caret, t.palette.focus);
            }
        }
        canvas.pop_clip();
    }

    fn wants_tick(&self) -> bool {
        self.checks_words() && self.spelling.is_asking()
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.disabled || !ctx.is_focused(self.id) || self.text_rect.is_empty() {
            return None;
        }
        let (doc, sel) = self.editor.committed_document();
        crate::input::set_editor_document(self.id, &doc, sel);
        crate::input::set_ime_kind(self.kind);
        self.caret_rect(ctx)
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled {
            return EventResponse {
                cursor: match event {
                    Event::PointerMove(pos) if self.bounds.contains(*pos) => {
                        Some(CursorIcon::NotAllowed)
                    }
                    _ => None,
                },
                ..EventResponse::IGNORED
            };
        }
        if self.layout.is_none() {
            self.reflow(super::copy_size(ctx));
        }
        let focused = ctx.is_focused(self.id);
        let revision = self.editor.buffer.revision();
        let edited = focused
            .then(|| text_edit::receive(self.id, event, |edit| self.accessible_edit(edit)))
            .flatten();
        match event {
            Event::TextInput(_) if edited == Some(true) => {}
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
            }
            | Event::MultiClick {
                pos,
                button: MouseButton::Left,
                modifiers,
                ..
            } => {
                if !self.bounds.contains(*pos) {
                    self.stop_drag();
                    self.settle_preedit();
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                let count = if let Event::MultiClick { count, .. } = event {
                    *count
                } else {
                    1
                };
                if let Some(layout) = &self.layout {
                    let origin = self.origin(layout);
                    self.editor.pointer_down(
                        Point::new(pos.x - origin.x, pos.y - origin.y),
                        count,
                        modifiers.shift,
                        layout,
                    );
                }
                self.hovered = true;
                self.drag = Some(*pos);
                self.still = StillPress::at(*pos);
                self.blink.restart();
                self.reveal();
                if count > 1 {
                    self.offer_selection();
                }
                return EventResponse {
                    request_focus: true,
                    cursor: Some(CursorIcon::Text),
                    request_tick: self.wants_tick(true, ctx),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Middle,
                ..
            } if self.bounds.contains(*pos) => {
                let marked = self.clipboard.read_selection();
                let value = marked.map(|t| if M { t } else { one_line(&t, self.joint) });
                let (Some(value), Some(layout)) = (value.filter(|v| !v.is_empty()), &self.layout)
                else {
                    return EventResponse::IGNORED;
                };
                let origin = self.origin(layout);
                let at = Point::new(pos.x - origin.x, pos.y - origin.y);
                self.editor.pointer_down(at, 1, false, layout);
                self.editor.pointer_up();
                self.editor.paste_text(&value);
                self.reflow(super::copy_size(ctx));
                self.blink.restart();
                self.reveal();
                return EventResponse {
                    request_focus: true,
                    request_tick: self.wants_blink(true, ctx),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos) => {
                let old = self.hovered;
                self.hovered = self.bounds.contains(*pos);
                if self.drag.is_none() {
                    return EventResponse {
                        needs_repaint: old != self.hovered,
                        request_tick: self.wants_blink(focused, ctx) || self.awaits_words(focused),
                        cursor: if self.hovered {
                            Some(CursorIcon::Text)
                        } else if old {
                            Some(CursorIcon::Default)
                        } else {
                            None
                        },
                        ..EventResponse::IGNORED
                    };
                }
                self.drag = Some(*pos);
                self.blink.restart();
                if self.still.moved(*pos) {
                    self.extend_drag(*pos, ctx.theme.spacing.s4);
                }
                return EventResponse {
                    request_tick: self.wants_tick(focused, ctx),
                    cursor: Some(CursorIcon::Text),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::Tick { dt_ms } => {
                let mut needs_repaint = self.checks_words() && self.spelling.has_news();
                if let Some(pos) = self.drag {
                    if self.needs_drag_tick() && *dt_ms > 0. {
                        let before = (self.scroll_x, self.scroll_y, self.editor.selection);
                        self.blink.restart();
                        self.extend_drag(
                            pos,
                            ctx.theme.spacing.s4
                                * (dt_ms / ctx.theme.motion.fast_ms.max(1.)).clamp(0., 1.),
                        );
                        needs_repaint |=
                            before != (self.scroll_x, self.scroll_y, self.editor.selection);
                    }
                } else if self.wants_blink(focused, ctx) && *dt_ms > 0. {
                    needs_repaint |= self.blink.advance(*dt_ms);
                }
                return EventResponse {
                    request_tick: self.wants_tick(focused, ctx),
                    needs_repaint,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } if self.is_pressed() => {
                self.stop_drag();
                self.offer_selection();
                self.blink.restart();
                self.hovered = self.bounds.contains(*pos);
                return EventResponse {
                    request_tick: self.wants_blink(focused, ctx) || self.awaits_words(focused),
                    cursor: Some(if self.hovered {
                        CursorIcon::Text
                    } else {
                        CursorIcon::Default
                    }),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::Scroll { pos, delta_y, .. } if M && self.bounds.contains(*pos) => {
                let max = self.layout.as_ref().map_or(0., |l| self.room(l));
                let next = (self.scroll_y + delta_y).clamp(0., max);
                if next == self.scroll_y {
                    return EventResponse {
                        request_tick: self.wants_tick(focused, ctx),
                        ..EventResponse::IGNORED
                    };
                }
                self.scroll_y = next;
                return EventResponse {
                    request_tick: self.wants_tick(focused, ctx),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } if focused => {
                self.stop_drag();
                self.blink.restart();
                let composing = self.composition().is_some();
                self.cancel_preedit();
                return EventResponse {
                    release_focus: !composing,
                    request_tick: composing && self.wants_blink(true, ctx),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::KeyDown { key, modifiers, .. } if focused => {
                let enter = *key == Key::Enter && *modifiers == Modifiers::default();
                self.submitted |= !M && enter && self.composition().is_none();
                if !self.key(*key, *modifiers) {
                    return EventResponse {
                        request_tick: self.wants_tick(focused, ctx),
                        ..EventResponse::IGNORED
                    };
                }
            }
            Event::Ime(ime) if focused => {
                self.stop_drag();
                self.ime_started = matches!(ime, crate::ImeEvent::Start);
                self.editor.handle_ime(ime);
            }
            Event::TextInput(text) if focused => {
                self.ime_started = false;
                let value = if M {
                    text.clone()
                } else {
                    sanitize_single_line(text)
                };
                if value.is_empty() {
                    return EventResponse {
                        request_tick: self.wants_tick(focused, ctx),
                        ..EventResponse::IGNORED
                    };
                }
                if self.composition().is_some() {
                    self.editor.commit_composition(&value);
                } else {
                    self.editor.apply(Edit::Insert(value), None);
                }
            }
            Event::FocusLost | Event::FocusGained => {
                let lost = matches!(event, Event::FocusLost);
                if lost {
                    self.settle_preedit();
                }
                self.stop_drag();
                self.blink.restart();
                return EventResponse {
                    needs_repaint: true,
                    request_tick: !lost
                        && (self.wants_blink(focused, ctx) || self.awaits_words(focused)),
                    ..EventResponse::IGNORED
                };
            }
            _ => {
                return EventResponse {
                    request_tick: self.wants_tick(focused, ctx),
                    ..EventResponse::IGNORED
                };
            }
        }
        if revision != self.editor.buffer.revision() {
            self.reflow(super::copy_size(ctx));
        }
        self.blink.restart();
        self.reveal();
        EventResponse {
            request_tick: self.wants_blink(focused, ctx) || self.awaits_words(focused),
            ..EventResponse::HANDLED_REPAINT
        }
    }
}

/// The lines and columns of a pasted text in one line, with `joint` between them, so that the last
/// word of one line does not grow together with the first of the next.
fn one_line(input: &str, joint: char) -> String {
    let parts = input.split(['\n', '\r', '\t']);
    let parts = parts.map(sanitize_single_line).filter(|p| !p.is_empty());
    parts
        .collect::<Vec<_>>()
        .join(joint.encode_utf8(&mut [0; 4]))
}

fn sanitize_single_line(input: &str) -> String {
    input.chars().filter(|c| !c.is_control()).collect()
}
