//! `SearchField` with leading vector search icon and trailing clear button.

use super::{
    Control, TextBox,
    icon::{IconName, square, symbol},
    tabs::{FOCUS, focus},
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, Insets, Key, LayoutNode, Modifiers, MouseButton, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, widget::keyboard_action,
};

/// Single-line search with a persistent leading symbol and a conditional clear action.
/// Escape clears nonempty queries without leaving the field.
#[derive(Debug)]
pub struct SearchField {
    id: WidgetId,
    field: TextBox,
    bounds: Rect,
    clear: Control,
    changed: bool,
    label: Option<String>,
    results: bool,
    key: Option<Key>,
}
impl Default for SearchField {
    fn default() -> Self {
        Self::new()
    }
}
impl SearchField {
    /// Creates an empty search field.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            field: TextBox::new()
                .with_label("Search")
                .with_placeholder("Search"),
            bounds: Rect::ZERO,
            clear: Control::new(),
            changed: false,
            label: None,
            results: false,
            key: None,
        }
    }
    /// Sets the accessible name (`"Search projects"`); the placeholder is only a hint.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Sets the empty-field hint.
    #[must_use]
    pub fn with_placeholder(mut self, hint: impl Into<String>) -> Self {
        self.field = self.field.with_placeholder(hint);
        self
    }
    /// Sets the initial query.
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.field = self.field.with_value(value);
        self
    }
    /// Sets the query and resets editing history.
    pub fn set_value(&mut self, value: impl Into<String>) {
        self.field.set_value(value);
        self.field.set_caret(self.value().chars().count());
        self.clear.reset();
    }
    /// Current query.
    #[must_use]
    pub fn value(&self) -> &str {
        self.field.value()
    }
    /// Enables or disables both editing and clearing.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.field.set_disabled(disabled);
        self.clear.reset();
    }
    /// Returns the clear target only while a query exists.
    #[must_use]
    pub fn clear_bounds(&self) -> Option<Rect> {
        (!self.value().is_empty()).then_some(self.clear.bounds)
    }
    /// Consumes the user edit flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Keeps Up, Down and Enter for a list of results below, which shows its marked row while the
    /// person goes on typing here. [`Self::take_key`] tells them.
    ///
    /// ```
    /// use rusty_gui::prelude::*;
    ///
    /// fn after_each_event(field: &mut SearchField, results: &mut SuggestionList) {
    ///     if let Some(key) = field.take_key() {
    ///         results.handle_key(key);
    ///     }
    /// }
    /// # after_each_event(
    /// #     &mut SearchField::new().with_results(true),
    /// #     &mut SuggestionList::new(vec![]),
    /// # );
    /// ```
    #[must_use]
    pub fn with_results(mut self, results: bool) -> Self {
        self.results = results;
        self
    }
    /// Up, Down or Enter, if the last event was that key, pressed alone in this field and not
    /// meant for a word still being composed. Only with [`Self::with_results`].
    pub fn take_key(&mut self) -> Option<Key> {
        self.key.take()
    }
    /// Selected bytes of the query, in document order.
    pub(super) fn selected_range(&self) -> std::ops::Range<usize> {
        self.field.selected_range()
    }
    fn clear_query(&mut self) {
        self.set_value("");
        self.changed = true;
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: ctx.is_focused(self.id).then_some(self.field.id()),
            ..*ctx
        }
    }
}
impl Widget for SearchField {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.field.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let side = ctx.control_height();
        self.clear.bounds = Rect::new(r.right() - side, r.y, side, r.height);
        let enabled = !self.field.is_disabled();
        // The words begin 8 px after the magnifier, as in every other control with an icon. The
        // field below adds its own padding.
        let s = ctx.theme.spacing;
        let icon_end = s.s1 + (side + s.s4) * 0.5;
        let left = (icon_end + s.s2 - s.s3).max(0.);
        let mut field = self.field.layout(
            r.inset(Insets {
                left,
                right: side,
                ..Insets::ZERO
            }),
            &self.child(ctx),
        );
        // The outer node is the search box; hide the wrapped text field from assistive tech.
        if let Some(sem) = field.semantics.as_mut() {
            sem.states.hidden = true;
        }
        let mut children = vec![field];
        if let Some(clear) = self.clear_bounds() {
            children.push(
                LayoutNode::new(self.clear.id, "Clear search", WidgetRole::Control, clear)
                    .with_interactive(enabled)
                    .with_contrast(
                        ctx.theme.palette.muted,
                        ctx.theme.palette.surface_sunken,
                        true,
                    ),
            );
        }
        // The built-in "Search" hint doubles as a fine name; only a distinct hint is reported.
        let name = self.label.as_deref().unwrap_or("Search");
        let hint = Some(self.field.placeholder()).filter(|h| !h.eq_ignore_ascii_case(name));
        LayoutNode::new(self.id, "Search", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::SearchBox)
                    .named(name)
                    .with_placeholder(hint.unwrap_or_default())
                    .with_text_value(self.value())
                    .with_text_selection(self.selected_range())
                    .disabled(!enabled)
                    .with_actions(&[AccessActionKind::Focus, AccessActionKind::SetValue]),
            )
            .with_interactive(enabled)
            .with_children(children)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.field.is_disabled() {
            return EventResponse::IGNORED;
        }
        if target == self.clear.id && matches!(action, AccessAction::Press) {
            self.clear_query();
            return EventResponse::HANDLED_REPAINT;
        }
        keyboard_action(self, target, action, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.control());
        let disabled = self.field.is_disabled();
        if ctx.is_focus_visible(self.id) && !disabled {
            focus(c, self.bounds, radii, ctx);
        }
        let focused = ctx.is_focused(self.id) && !disabled;
        let (border, border_width) = if disabled {
            (p.border_subtle, t.border_width())
        } else if focused {
            (p.focus, t.input_border_width())
        } else {
            (
                p.field_border(self.field.is_hovered() || self.clear.hovered),
                t.border_width(),
            )
        };
        c.fill_rounded_rect(
            self.bounds,
            radii,
            if disabled { p.bg } else { p.surface_sunken },
        );
        c.stroke_rounded_rect(self.bounds, radii, border_width, border);
        let leading = Rect::new(
            self.bounds.x + s.s1,
            self.bounds.y,
            ctx.control_height(),
            self.bounds.height,
        );
        symbol(c, square(leading, s.s4), IconName::Search, p.muted, ctx);
        // Keep the editor's scroll, selection and caret, with one shared outer frame.
        c.push_clip(self.field.text_rect());
        self.field.paint(c, &self.child(ctx));
        c.pop_clip();
        if let Some(clear) = self.clear_bounds() {
            let pad = s.s1;
            if self.clear.hovered {
                c.fill_rounded_rect(
                    clear.inset(Insets::all(pad)),
                    radii.inner(pad),
                    if self.clear.pressed { p.press } else { p.hover },
                );
            }
            symbol(
                c,
                square(clear, s.s4),
                IconName::Close,
                if self.clear.hovered { p.text } else { p.muted },
                ctx,
            );
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let caret = self.field.ime_cursor_rect(&self.child(ctx))?;
        // The field inside is hidden from assistive technology.
        crate::input::note_editor(self.id);
        Some(caret)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.key = None;
        if self.field.is_disabled() {
            return EventResponse {
                cursor: match e {
                    Event::PointerMove(pos) if self.bounds.contains(*pos) => {
                        Some(crate::input::CursorIcon::NotAllowed)
                    }
                    _ => None,
                },
                ..EventResponse::IGNORED
            };
        }
        if let Event::KeyDown {
            key: key @ (Key::ArrowUp | Key::ArrowDown | Key::Enter),
            modifiers,
            ..
        } = *e
        {
            let typing = ctx.is_focused(self.id) && self.field.composition().is_none();
            if self.results && typing && modifiers == Modifiers::default() {
                self.key = Some(key);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        if let Some(clear) = self.clear_bounds() {
            match *e {
                Event::KeyDown {
                    key: Key::Escape, ..
                } if ctx.is_focused(self.id) && self.field.composition().is_none() => {
                    self.clear_query();
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    ..
                } if clear.contains(pos) => {
                    return self.clear.handle(e, ctx).0;
                }
                Event::PointerUp {
                    button: MouseButton::Left,
                    ..
                } if self.clear.pressed => {
                    let (response, clicked) = self.clear.handle(e, ctx);
                    if clicked {
                        self.clear_query();
                    }
                    return response;
                }
                Event::PointerMove(_) | Event::FocusLost => {
                    let (response, _) = self.clear.handle(e, ctx);
                    let before = self.field.revision();
                    let mut response = response.merge(self.field.handle_event(e, &self.child(ctx)));
                    self.changed |= before != self.field.revision();
                    if matches!(e,Event::PointerMove(pos) if clear.contains(*pos))
                        && !self.field.is_pressed()
                    {
                        response.cursor = Some(crate::input::CursorIcon::Pointer);
                    }
                    return response;
                }
                _ => {}
            }
        }
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = *e
        {
            if self.bounds.contains(pos) && !self.field.bounds().contains(pos) {
                self.field.set_caret(if pos.x < self.field.bounds().x {
                    0
                } else {
                    self.value().chars().count()
                });
                return FOCUS;
            }
        }
        if matches!(e, Event::TextInput(_)) {
            crate::accessibility::text_edit::pass_on(self.id, self.field.id());
        }
        let before = self.field.revision();
        let response = self.field.handle_event(e, &self.child(ctx));
        self.changed |= before != self.field.revision();
        if self.value().is_empty() {
            self.clear.reset();
        }
        response
    }
}
