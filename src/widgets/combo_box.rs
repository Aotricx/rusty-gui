//! Searchable, keyboard-accessible combo box widget.
use super::{PickList, SearchField};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, Event, EventResponse, Key,
    LayerStack, LayoutNode, MouseButton, Rect, Semantics, Size, UiContext, Widget, WidgetId,
    widget::keyboard_action,
};
use std::{cell::RefCell, rc::Rc};

/// An editable search field with a listbox. Selection indices always refer
/// to the original options, even while the list is filtered.
#[derive(Debug)]
pub struct ComboBox {
    field: SearchField,
    popup: PickList,
    bounds: Rect,
    options: Vec<(WidgetId, Rc<str>, String)>,
    matches: Vec<usize>,
    selected: Option<usize>,
    disabled: bool,
    /// The button went down in the field, which hears of everything until it goes up.
    selecting: bool,
    label: Option<String>,
}
impl ComboBox {
    /// Creates an empty query with no committed selection.
    pub fn new(options: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let options: Vec<_> = options
            .into_iter()
            .map(|s| {
                let label: String = s.into();
                let folded = label.to_lowercase();
                (WidgetId::next(), Rc::from(label), folded)
            })
            .collect();
        Self {
            field: SearchField::new(),
            popup: PickList::new(Vec::<String>::new()),
            bounds: Rect::ZERO,
            matches: (0..options.len()).collect(),
            options,
            selected: None,
            disabled: false,
            selecting: false,
            label: None,
        }
    }
    /// Sets the accessible name, normally the visible field label (`"Assignee"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Changes the hint shown while the search field is empty.
    #[must_use]
    pub fn with_placeholder(mut self, hint: impl Into<String>) -> Self {
        self.field = self.field.with_placeholder(hint);
        self
    }
    /// Shares the host's dismissal stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.popup = self.popup.with_layers(layers);
        self
    }
    /// Constrains the popup to the window.
    pub fn set_viewport(&mut self, v: Rect) {
        self.popup.set_viewport(v)
    }
    /// Current text, including uncommitted edits.
    pub fn query(&self) -> &str {
        self.field.value()
    }
    /// Matching option indices in display order.
    pub fn matches(&self) -> &[usize] {
        &self.matches
    }
    /// Last committed option, cleared when the query changes.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    /// Whether the listbox is visible.
    pub fn is_open(&self) -> bool {
        self.popup.is_open()
    }
    /// Current popup bounds in window coordinates.
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.popup.overlay_bounds()
    }
    /// Dismisses the list while preserving the current query and selection.
    pub fn close(&mut self) {
        self.popup.close();
    }
    /// Resets both query and selection.
    pub fn clear(&mut self) {
        self.popup.close();
        self.selected = None;
        self.field.set_value("");
        self.filter();
    }
    /// Disables editing and closes the popup.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        self.field.set_disabled(disabled);
        if disabled {
            self.selecting = false;
            self.popup.close();
        }
    }
    fn filter(&mut self) {
        let needle = self.query().to_lowercase();
        self.matches = self
            .options
            .iter()
            .enumerate()
            .filter_map(|(i, (_, _, folded))| folded.contains(&needle).then_some(i))
            .collect();
    }
    pub(super) fn show(&mut self, c: &UiContext<'_>) {
        let options: Vec<_> = self
            .matches
            .iter()
            .map(|&i| (self.options[i].0, self.options[i].1.clone()))
            .collect();
        self.popup.show_results(self.id(), self.bounds, options, c);
    }
}
impl Widget for ComboBox {
    fn id(&self) -> WidgetId {
        self.field.id()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.field.measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut node = self.field.layout(r, c);
        node.label = "ComboBox".into();
        node.semantics = Some(
            Semantics::new(AccessRole::ComboBox)
                .named(self.label.as_deref().unwrap_or("Search and select"))
                .with_text_value(self.query())
                .with_text_selection(self.field.selected_range())
                .expanded(self.is_open())
                .disabled(self.disabled)
                .with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::SetValue,
                    AccessActionKind::Expand,
                    AccessActionKind::Collapse,
                ]),
        );
        if self.is_open() {
            if let Some(popup) = self.popup.layout(r, c).children.pop() {
                node.children.push(popup);
            }
        }
        node
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.field.paint(canvas, c);
        self.popup.paint_popup(canvas, c);
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.field.ime_cursor_rect(c)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        if self.is_open() && !self.popup.top() {
            return EventResponse::IGNORED;
        }
        if self.is_open() && matches!(action, AccessAction::Press) {
            if let Some(row) = self.popup.option_bounds(target, c) {
                return crate::widget::pointer_action(self, row.center(), c);
            }
        }
        let key = match action {
            AccessAction::Expand if !self.is_open() => Some(Key::ArrowDown),
            AccessAction::Collapse if self.is_open() => Some(Key::Escape),
            _ => None,
        };
        match key {
            Some(key) if target == self.id() => {
                let focused = UiContext {
                    focused: Some(target),
                    ..*c
                };
                let mut response = self.handle_event(
                    &Event::KeyDown {
                        keypad: false,
                        key,
                        modifiers: crate::Modifiers::default(),
                    },
                    &focused,
                );
                response.request_focus |= response.handled;
                response
            }
            _ => keyboard_action(self, target, action, c),
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        if self.disabled || self.is_open() && !self.popup.top() {
            return EventResponse::IGNORED;
        }
        if let Some(popup) = self.overlay_bounds() {
            let route = match *e {
                Event::KeyDown {
                    key: Key::ArrowUp | Key::ArrowDown | Key::Enter | Key::Escape | Key::Tab,
                    ..
                } => true,
                Event::PointerDown { pos, .. } => !self.bounds.contains_half_open(pos),
                Event::PointerMove(pos) => !self.selecting && popup.contains_half_open(pos),
                Event::Scroll { pos, .. } => popup.contains_half_open(pos),
                Event::PointerUp { pos, .. } => {
                    !self.selecting && !self.bounds.contains_half_open(pos)
                }
                Event::FocusLost => {
                    self.popup.close();
                    false
                }
                _ => false,
            };
            if route {
                let result = self.popup.handle_event(e, c);
                if !self.is_open() {
                    if let Some(i) = self
                        .popup
                        .selected()
                        .and_then(|i| self.matches.get(i))
                        .copied()
                    {
                        self.selected = Some(i);
                        self.field.set_value(self.options[i].1.to_string());
                        self.filter();
                    }
                }
                return result;
            }
        } else if c.is_focused(self.id())
            && matches!(
                e,
                Event::KeyDown {
                    key: Key::ArrowDown | Key::ArrowUp | Key::Enter,
                    ..
                }
            )
        {
            self.show(c);
            if matches!(
                e,
                Event::KeyDown {
                    key: Key::ArrowUp,
                    ..
                }
            ) {
                self.popup.handle_event(
                    &Event::KeyDown {
                        keypad: false,
                        key: Key::End,
                        modifiers: Default::default(),
                    },
                    c,
                );
            }
            return EventResponse::HANDLED_REPAINT;
        }
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = *e
        {
            if !self.bounds.contains_half_open(pos) {
                return EventResponse::IGNORED;
            }
            if !self.is_open() {
                self.show(c);
            }
            self.selecting = true;
        }
        if matches!(e, Event::PointerUp { .. } | Event::FocusLost) {
            self.selecting = false;
        }
        let before = matches!(e, Event::Ime(_)).then(|| self.query().to_owned());
        let response = self.field.handle_event(e, c);
        if self.field.take_changed() || before.is_some_and(|text| text != self.query()) {
            self.selected = None;
            self.filter();
            // Escape empties the field; reopening would swallow the next one too.
            if !matches!(
                e,
                Event::KeyDown {
                    key: Key::Escape,
                    ..
                }
            ) {
                self.show(c);
            }
        }
        response
    }
}
