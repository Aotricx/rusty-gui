//! Event, focus and hover routing for container widgets that own a dynamic list of children.
//!
//! A container builds one [`RouteItem`] per child for each event and calls
//! [`Router::route`]. The router implements pointer capture (the child that accepted a
//! press keeps receiving moves and the release), hover exit, topmost hit testing with
//! half-open rectangles, keyboard delivery to the focused child, Tab / Shift+Tab traversal
//! across children and broadcast of window events. It owns no widgets and no geometry, so it
//! works for lists, grids, stacks and transcripts alike.
//!
//! Children are addressed by a caller-chosen stable key (`K`), which keeps focus, capture
//! and hover attached to the right child across reorders and rebuilds.

use crate::event::{Event, EventResponse, Key, Modifiers};
use crate::geometry::{Point, Rect};
use crate::widget::{UiContext, Widget, WidgetId};

/// One child as presented to [`Router::route`] for a single event.
pub struct RouteItem<'a, K> {
    /// Stable key of the child.
    pub key: K,
    /// Hit rectangle in window coordinates.
    pub rect: Rect,
    /// Whether the child takes part in Tab traversal.
    pub focusable: bool,
    /// The child is itself a container: when Tab enters it, it receives that Tab (with
    /// itself focused) so it can select its first or last control. Leaf children (for
    /// example text editors, which insert a tab character) never receive the entry Tab.
    pub nested: bool,
    /// The child.
    pub widget: &'a mut dyn Widget,
}

impl<'a, K> RouteItem<'a, K> {
    /// A leaf child that is reachable by Tab.
    pub fn leaf(key: K, rect: Rect, widget: &'a mut dyn Widget) -> Self {
        Self {
            key,
            rect,
            focusable: true,
            nested: false,
            widget,
        }
    }

    /// A container child that is reachable by Tab and moves focus inside itself.
    pub fn nested(key: K, rect: Rect, widget: &'a mut dyn Widget) -> Self {
        Self {
            key,
            rect,
            focusable: true,
            nested: true,
            widget,
        }
    }

    /// Sets whether Tab traversal stops at this child.
    #[must_use]
    pub fn with_focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }
}

/// Pointer capture, hover and focus bookkeeping for a container.
#[derive(Debug, Clone)]
pub struct Router<K> {
    pressed: Option<K>,
    hovered: Option<K>,
    focus: Option<K>,
}

impl<K> Default for Router<K> {
    fn default() -> Self {
        Self {
            pressed: None,
            hovered: None,
            focus: None,
        }
    }
}

/// A pointer position no child contains; delivered as a move to tell a child the pointer left.
const OUTSIDE: Point = Point { x: -1.0, y: -1.0 };

impl<K: Clone + PartialEq> Router<K> {
    /// Creates a router with no focus, hover or capture.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Key of the child holding keyboard focus.
    #[must_use]
    pub fn focused(&self) -> Option<&K> {
        self.focus.as_ref()
    }

    /// Key of the child under the pointer.
    #[must_use]
    pub fn hovered(&self) -> Option<&K> {
        self.hovered.as_ref()
    }

    /// Key of the child that accepted the press currently in progress.
    #[must_use]
    pub fn captured(&self) -> Option<&K> {
        self.pressed.as_ref()
    }

    /// Moves focus to `key` (the container must still request focus from its own parent).
    pub fn set_focused(&mut self, key: Option<K>) {
        self.focus = key;
    }

    /// Forgets children that no longer exist.
    pub fn retain(&mut self, alive: impl Fn(&K) -> bool) {
        for slot in [&mut self.pressed, &mut self.hovered, &mut self.focus] {
            if slot.as_ref().is_some_and(|k| !alive(k)) {
                *slot = None;
            }
        }
    }

    /// The context a child sees: it holds focus only when the container does and the router
    /// pointed at it.
    #[must_use]
    pub fn child_ctx<'a>(
        &self,
        container: WidgetId,
        key: &K,
        child: WidgetId,
        ctx: &UiContext<'a>,
    ) -> UiContext<'a> {
        let focused =
            (ctx.is_focused(container) && self.focus.as_ref() == Some(key)).then_some(child);
        UiContext { focused, ..*ctx }
    }

    /// The context for children that are not individually addressed (layout and paint
    /// passes): names the focused child's id when the container is focused, otherwise nothing.
    #[must_use]
    pub fn paint_ctx<'a>(
        &self,
        container: WidgetId,
        focused_child: Option<WidgetId>,
        ctx: &UiContext<'a>,
    ) -> UiContext<'a> {
        let focused = if ctx.is_focused(container) {
            focused_child
        } else {
            None
        };
        UiContext { focused, ..*ctx }
    }

    fn deliver(
        &mut self,
        container: WidgetId,
        items: &mut [RouteItem<'_, K>],
        at: usize,
        event: &Event,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child_ctx = self.child_ctx(container, &items[at].key, items[at].widget.id(), ctx);
        let r = items[at].widget.handle_event(event, &child_ctx);
        if r.request_focus {
            self.focus = Some(items[at].key.clone());
        } else if r.release_focus && self.focus.as_ref() == Some(&items[at].key) {
            self.focus = None;
        }
        r
    }

    fn hit(items: &[RouteItem<'_, K>], pos: Point) -> Option<usize> {
        items.iter().rposition(|i| i.rect.contains_half_open(pos))
    }

    fn index(items: &[RouteItem<'_, K>], key: &K) -> Option<usize> {
        items.iter().position(|i| &i.key == key)
    }

    fn broadcast(
        &mut self,
        container: WidgetId,
        items: &mut [RouteItem<'_, K>],
        event: &Event,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let mut merged = EventResponse::IGNORED;
        for at in 0..items.len() {
            let r = self.deliver(container, items, at, event, ctx);
            merged = merged.merge(r);
        }
        merged
    }

    /// Moves focus to the next (or previous) focusable child, wrapping out of the container
    /// at either end (the response then releases the container's own focus).
    pub fn traverse(
        &mut self,
        container: WidgetId,
        items: &mut [RouteItem<'_, K>],
        back: bool,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let current = self.focus.as_ref().and_then(|k| Self::index(items, k));
        let next = match (current, back) {
            (Some(i), false) => (i + 1..items.len()).find(|&j| items[j].focusable),
            (Some(i), true) => (0..i).rev().find(|&j| items[j].focusable),
            (None, false) => (0..items.len()).find(|&j| items[j].focusable),
            (None, true) => (0..items.len()).rev().find(|&j| items[j].focusable),
        };
        let own = ctx.is_focused(container);
        let Some(next) = next else {
            self.focus = None;
            return EventResponse {
                release_focus: own,
                needs_repaint: own,
                ..EventResponse::IGNORED
            };
        };
        self.focus = Some(items[next].key.clone());
        if items[next].nested {
            // Let the child move focus into its first (or last) control.
            let child_ctx = UiContext {
                focused: Some(items[next].widget.id()),
                ..*ctx
            };
            let tab = Event::KeyDown {
                keypad: false,
                key: Key::Tab,
                modifiers: Modifiers {
                    shift: back,
                    ..Modifiers::default()
                },
            };
            let _ = items[next].widget.handle_event(&tab, &child_ctx);
        }
        EventResponse {
            handled: true,
            needs_repaint: true,
            request_focus: true,
            ..EventResponse::IGNORED
        }
    }

    /// Routes `event` to the children of `container`. `items` are in paint order (the last is
    /// topmost). Returns the merged response; the container forwards `request_focus` and
    /// `release_focus` to its own parent.
    pub fn route(
        &mut self,
        container: WidgetId,
        items: &mut [RouteItem<'_, K>],
        event: &Event,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let own = ctx.is_focused(container);
        if ctx.focused.is_some() && !own {
            self.focus = None;
        }
        match event {
            Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } => {
                let target = Self::hit(items, *pos);
                let mut merged = EventResponse::IGNORED;
                // A focused child elsewhere hears presses so it can end edits and let go.
                if let Some(f) = self
                    .focus
                    .as_ref()
                    .and_then(|k| Self::index(items, k))
                    .filter(|&f| Some(f) != target)
                {
                    let r = self.deliver(container, items, f, event, ctx);
                    merged = merged.merge(EventResponse {
                        handled: false,
                        request_focus: false,
                        ..r
                    });
                }
                let Some(at) = target else {
                    return merged;
                };
                if matches!(event, Event::PointerDown { .. }) {
                    let key = items[at].key.clone();
                    if self.hovered.as_ref() != Some(&key) {
                        if let Some(old) = self.hovered.take().and_then(|k| Self::index(items, &k))
                        {
                            let leave = Event::PointerMove(OUTSIDE);
                            merged = merged.merge(self.deliver(container, items, old, &leave, ctx));
                        }
                        self.hovered = Some(key.clone());
                    }
                    self.pressed = Some(key);
                }
                merged.merge(self.deliver(container, items, at, event, ctx))
            }
            Event::PointerUp { pos, .. } => {
                let target = self
                    .pressed
                    .take()
                    .and_then(|k| Self::index(items, &k))
                    .or_else(|| Self::hit(items, *pos));
                match target {
                    Some(at) => self.deliver(container, items, at, event, ctx),
                    None => EventResponse::IGNORED,
                }
            }
            Event::PointerMove(pos) => {
                let target = self
                    .pressed
                    .clone()
                    .and_then(|k| Self::index(items, &k))
                    .or_else(|| Self::hit(items, *pos));
                let key = target.map(|i| items[i].key.clone());
                let mut merged = EventResponse::IGNORED;
                if self.hovered != key {
                    if let Some(old) = self.hovered.take().and_then(|k| Self::index(items, &k)) {
                        merged = merged.merge(self.deliver(
                            container,
                            items,
                            old,
                            &Event::PointerMove(OUTSIDE),
                            ctx,
                        ));
                    }
                    self.hovered = key;
                    merged.needs_repaint = true;
                }
                if let Some(at) = target {
                    merged = merged.merge(self.deliver(container, items, at, event, ctx));
                }
                merged
            }
            Event::Scroll { pos, .. }
            | Event::ContextMenu { pos }
            | Event::LongPress { pos }
            | Event::FileDrop { pos, .. } => match Self::hit(items, *pos) {
                Some(at) => self.deliver(container, items, at, event, ctx),
                None => EventResponse::IGNORED,
            },
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } if !modifiers.alt && !modifiers.ctrl && !modifiers.meta => {
                if !own && ctx.focused.is_some() {
                    return EventResponse::IGNORED;
                }
                if own {
                    if let Some(at) = self.focus.as_ref().and_then(|k| Self::index(items, k)) {
                        let r = self.deliver(container, items, at, event, ctx);
                        if r.handled {
                            return r;
                        }
                        // A child that let go at its end is where the next one is counted from.
                        self.focus = Some(items[at].key.clone());
                    }
                }
                self.traverse(container, items, modifiers.shift, ctx)
            }
            Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_) | Event::Ime(_) => {
                if !own {
                    return EventResponse::IGNORED;
                }
                match self.focus.as_ref().and_then(|k| Self::index(items, k)) {
                    Some(at) => self.deliver(container, items, at, event, ctx),
                    None => EventResponse::IGNORED,
                }
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hovered = None;
                self.broadcast(container, items, event, ctx)
            }
            _ => self.broadcast(container, items, event, ctx),
        }
    }
}
