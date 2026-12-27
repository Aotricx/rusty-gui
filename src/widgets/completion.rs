//! Caret-anchored, revision-checked suggestions for plain and rich text.
use super::{
    dialog::{Layer, place, surface},
    textbox::TextField,
};
use crate::{
    AccessAction, Canvas, Constraints, CornerRadii, Event, EventResponse, Insets, Key, LayerKind,
    LayerStack, LayoutNode, Rect, RichTextEditor, Shared, Size, Suggestion, SuggestionList,
    UiContext, Widget, WidgetId, WidgetRole,
    overlay::{AnchorPlacement, popup_area},
    text::is_grapheme_boundary,
};
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

/// A completion target. Query ranges are UTF-8 bytes in committed plain text.
pub trait CompletionEditor: Widget {
    /// Returns the current revision only for a replaceable range ending at a collapsed caret.
    fn completion_revision(&self, range: Range<usize>) -> Option<u64>;
    /// Rectangle to keep clear of the popup, in window coordinates.
    fn completion_anchor(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.ime_cursor_rect(ctx)
    }
    /// Checks the revision and caret again, then applies a single undoable edit.
    fn insert_completion(&mut self, intent: &CompletionIntent, text: &str, mention: bool) -> bool;
}
impl<const M: bool> CompletionEditor for TextField<M> {
    fn completion_anchor(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let caret = self.ime_cursor_rect(ctx)?;
        let r = self.bounds();
        Some(if M {
            caret
        } else {
            Rect::new(caret.x, r.y, caret.width, r.height)
        })
    }
    fn completion_revision(&self, range: Range<usize>) -> Option<u64> {
        let selected = self.selected_range();
        if self.is_disabled()
            || self.composition().is_some()
            || !selected.is_empty()
            || range.end != selected.end
            || self.value().get(range.clone()).is_none()
            || !is_grapheme_boundary(self.value(), range.start)
        {
            return None;
        }
        Some(self.completion_version())
    }
    fn insert_completion(&mut self, intent: &CompletionIntent, text: &str, _mention: bool) -> bool {
        if self.completion_revision(intent.range.clone()) != Some(intent.revision) {
            return false;
        }
        self.replace_completion(intent.range.clone(), text);
        true
    }
}
impl CompletionEditor for RichTextEditor {
    fn completion_revision(&self, range: Range<usize>) -> Option<u64> {
        let selection = self.editor().selection();
        if !self.can_edit_committed()
            || !selection.is_collapsed()
            || range.start > range.end
            || self.doc().flat_offset(selection.head) != range.end
        {
            return None;
        }
        let start = self.doc().pos_at(range.start);
        if start.block != selection.head.block
            || !is_grapheme_boundary(&self.doc().blocks[start.block].text(), start.offset)
        {
            return None;
        }
        Some(self.editor().revision())
    }
    fn insert_completion(&mut self, intent: &CompletionIntent, text: &str, mention: bool) -> bool {
        if self.completion_revision(intent.range.clone()) != Some(intent.revision) {
            return false;
        }
        self.try_edit_committed(intent.revision, |editor| {
            if mention {
                let start = editor.doc().pos_at(intent.range.start).offset;
                editor.insert_mention(start..editor.selection().head.offset, &intent.key, text);
            } else {
                editor.replace_flat(intent.range.clone(), text);
            }
        })
    }
}
/// A field that the application holds as well, see [`shared`](crate::shared).
impl<W: CompletionEditor> CompletionEditor for Shared<W> {
    fn completion_revision(&self, range: Range<usize>) -> Option<u64> {
        self.borrow().completion_revision(range)
    }
    fn completion_anchor(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.borrow().completion_anchor(ctx)
    }
    fn insert_completion(&mut self, intent: &CompletionIntent, text: &str, mention: bool) -> bool {
        self.borrow_mut().insert_completion(intent, text, mention)
    }
}

/// A result may ask the host for a command or insert text on its own.
pub struct CompletionItem {
    row: Suggestion,
    edit: Edit,
}
struct Edit {
    replacement: Option<String>,
    mention: bool,
    enter: bool,
}
impl CompletionItem {
    /// Reports a command to the host without changing the document.
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self::from_suggestion(Suggestion::new(key, title))
    }
    /// Reuses a result with an icon, detail or status.
    pub fn from_suggestion(row: Suggestion) -> Self {
        Self {
            row,
            edit: Edit {
                replacement: None,
                mention: false,
                enter: true,
            },
        }
    }
    /// Replaces only the query with literal text.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.edit.replacement = Some(text.into());
        self.edit.mention = false;
        self
    }
    /// Inserts a rich mention of this key or the literal label in a plain field.
    #[must_use]
    pub fn with_mention(mut self, label: impl Into<String>) -> Self {
        self.edit.replacement = Some(label.into());
        self.edit.mention = true;
        self
    }
    /// Let the owning field handle Enter instead by passing false.
    #[must_use]
    pub fn with_enter(mut self, accept: bool) -> Self {
        self.edit.enter = accept;
        self
    }
    /// Leaves this choice visible but unavailable.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.row = self.row.with_disabled(disabled);
        self
    }
}
/// The chosen command or insertion and its original document coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionIntent {
    /// Opaque result key.
    pub key: String,
    /// Original byte range, including any trigger.
    pub range: Range<usize>,
    /// Document version before acceptance.
    pub revision: u64,
}
#[derive(PartialEq, Eq, Clone)]
struct Query {
    range: Range<usize>,
    revision: u64,
}

/// Wraps a text box, text editor or rich editor. The host chooses the trigger and results.
/// For rich text, provide ranges within one block in the coordinates of `Doc::plain_text`.
pub struct Completion<W> {
    editor: W,
    choices: SuggestionList,
    edits: HashMap<String, Edit>,
    query: Option<Query>,
    suppressed: Option<Query>,
    token: Option<WidgetId>,
    intent: Option<CompletionIntent>,
    layer: Layer,
    popup: Option<Rect>,
    viewport: Option<Rect>,
}
impl<W: CompletionEditor> Completion<W> {
    /// Wraps the field, leaving Tab free and wrapping arrow navigation.
    pub fn new(editor: W) -> Self {
        Self {
            editor,
            choices: SuggestionList::new(vec![]).with_wrap(true),
            edits: HashMap::new(),
            query: None,
            suppressed: None,
            token: None,
            intent: None,
            layer: Layer::new(),
            popup: None,
            viewport: None,
        }
    }
    /// Shares the window's layer stack.
    #[must_use]
    pub fn with_layers(mut self, stack: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(stack);
        self
    }
    /// Opts into Tab acceptance. Escape then Tab, or Shift+Tab, still leaves the field.
    #[must_use]
    pub fn with_tab_accept(mut self, accept: bool) -> Self {
        self.choices = self.choices.with_tab_accept(accept);
        self
    }
    /// Limits the popup to a smaller available area, for example above an on-screen keyboard.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }
    /// The wrapped field.
    pub fn editor(&self) -> &W {
        &self.editor
    }
    /// Accesses the field. Edits invalidate outstanding queries.
    pub fn editor_mut(&mut self) -> &mut W {
        &mut self.editor
    }
    /// Starts a query for an explicit byte range, returning a token only when it changed.
    pub fn begin(&mut self, range: Range<usize>) -> Option<WidgetId> {
        let Some(revision) = self.editor.completion_revision(range.clone()) else {
            self.clear();
            return None;
        };
        let query = Query { range, revision };
        if self.query.as_ref() == Some(&query) || self.suppressed.as_ref() == Some(&query) {
            return None;
        }
        self.clear();
        self.suppressed = None;
        self.query = Some(query);
        let token = WidgetId::next();
        self.token = Some(token);
        Some(token)
    }
    fn valid(&self) -> bool {
        self.query
            .as_ref()
            .is_some_and(|q| self.editor.completion_revision(q.range.clone()) == Some(q.revision))
    }
    /// Supplies one page, or another page for the same command. Ignores late results.
    pub fn supply(&mut self, token: WidgetId, items: Vec<CompletionItem>) -> bool {
        if self.token != Some(token) {
            return false;
        }
        if !self.valid() {
            self.clear();
            return false;
        }
        self.edits.clear();
        let mut rows = Vec::with_capacity(items.len());
        for item in items {
            self.edits.insert(item.row.key().to_owned(), item.edit);
            rows.push(item.row);
        }
        self.choices.set_rows(rows);
        if self.choices.active_key().is_none() {
            self.choices.handle_key(Key::Home);
        }
        if self.edits.is_empty() {
            self.hide()
        }
        true
    }
    /// The current first or highlighted enabled result.
    pub fn active_key(&self) -> Option<&str> {
        self.choices.active_key()
    }
    /// The last placed menu.
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.popup
    }
    /// Consumes the accepted key and range, including for automatic insertions.
    pub fn take_intent(&mut self) -> Option<CompletionIntent> {
        self.intent.take()
    }
    fn hide(&mut self) {
        self.layer.remove();
        self.popup = None;
        self.choices.dismiss();
        self.edits.clear();
    }
    fn clear(&mut self) {
        self.hide();
        self.query = None;
        self.token = None;
    }
    /// Closes the popup and suppresses the same query until it changes.
    pub fn dismiss(&mut self) {
        if self.query.is_some() {
            self.suppressed = self.query.take();
        }
        self.clear()
    }
    fn accept(&mut self) {
        let Some(key) = self.choices.take_choice() else {
            return;
        };
        let Some(query) = self.query.as_ref().filter(|_| self.valid()) else {
            self.clear();
            return;
        };
        let Some(edit) = self.edits.get(&key) else {
            return;
        };
        let intent = CompletionIntent {
            key,
            range: query.range.clone(),
            revision: query.revision,
        };
        if let Some(text) = &edit.replacement {
            if self.editor.insert_completion(&intent, text, edit.mention) {
                self.intent = Some(intent);
            }
            self.clear();
        } else {
            self.intent = Some(intent);
            self.hide();
        }
    }
    fn place(&mut self, caret: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let s = ctx.theme.spacing;
        let viewport = self.viewport.or_else(popup_area);
        let room = viewport.map_or(f32::INFINITY, |v| {
            ((caret.y - v.y).max(v.bottom() - caret.bottom()) - 2. * s.s2)
                .max(ctx.control_height() + s.s2)
        });
        let width = viewport.map_or(s.s8 * 10., |v| {
            (v.width - 2. * s.s2).max(0.).min(s.s8 * 10.)
        });
        let size = self.choices.measure(
            Constraints::loose(Size::new(
                (width - s.s2).max(0.),
                (room.min(s.s8 * 10.) - s.s2).max(0.),
            )),
            ctx,
        );
        let r = place(
            caret,
            Size::new(width, size.height + s.s2),
            viewport,
            AnchorPlacement::BottomStart,
            ctx,
        );
        self.popup = Some(r);
        self.layer.register(LayerKind::Popover, vec![r], true);
        let mut node = LayoutNode::new(self.layer.id, "Completions", WidgetRole::Overlay, r);
        node.children
            .push(self.choices.layout(r.inset(Insets::all(s.s1)), ctx));
        node
    }
}
impl<W: CompletionEditor> Widget for Completion<W> {
    fn id(&self) -> WidgetId {
        self.editor.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.editor.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut node = self.editor.layout(r, ctx);
        if self.query.is_some() && !self.valid() {
            self.clear()
        }
        if !self.edits.is_empty() {
            if let Some(caret) = self.editor.completion_anchor(ctx) {
                node.children.push(self.place(caret, ctx));
            } else {
                self.popup = None;
                self.layer.remove();
            }
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.editor.paint(c, ctx);
        if let Some(r) = self.popup {
            surface(c, r, CornerRadii::all(ctx.theme.radii.lg), 3, ctx);
            self.choices.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.query.is_some() && (!self.valid() || matches!(e, Event::FocusLost | Event::Ime(_)))
        {
            self.clear();
        }
        // Escape can arrive before a provider has returned its first result.
        if self.popup.is_none()
            && self.query.is_some()
            && ctx.is_focused(self.id())
            && matches!(
                e,
                Event::KeyDown {
                    key: Key::Escape,
                    ..
                }
            )
        {
            self.dismiss();
            return EventResponse::HANDLED_REPAINT;
        }
        if self.popup.is_some() && !self.layer.top() {
            return EventResponse::IGNORED;
        }
        if self.popup.is_some() {
            if let Some(mut response) = self.layer.dismissal(e) {
                self.dismiss();
                response.release_focus = false;
                return response;
            }
            if let Event::KeyDown { key, modifiers, .. } = e {
                let enter_allowed = *key != Key::Enter
                    || self
                        .active_key()
                        .and_then(|id| self.edits.get(id))
                        .is_some_and(|edit| edit.enter);
                if ctx.is_focused(self.id())
                    && *modifiers == Default::default()
                    && enter_allowed
                    && self.choices.handle_key(*key)
                {
                    self.accept();
                    return EventResponse {
                        request_tick: self.editor.wants_tick(),
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                if *key == Key::Tab {
                    self.dismiss();
                }
            }
            if let Some(p) = e.pointer_position() {
                let response = self.choices.handle_event(e, ctx);
                self.accept();
                if response.handled || self.popup.is_some_and(|r| r.contains_half_open(p)) {
                    return response;
                }
            }
        }
        let response = self.editor.handle_event(e, ctx);
        if self.query.is_some() && !self.valid() {
            self.clear();
        }
        response
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.editor.ime_cursor_rect(ctx)
    }
    fn wants_tick(&self) -> bool {
        self.editor.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.editor.tick_interval_ms()
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.editor.handle_accessibility_action(target, action, ctx)
    }
}
