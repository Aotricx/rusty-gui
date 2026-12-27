//! Input for virtual rows. The router holds keys, never indices.
use super::*;
use crate::{
    AccessAction, Key, MouseButton, Point,
    input::{RouteItem, ring},
};

impl<K: Clone + Eq + Hash> WidgetList<K> {
    /// Makes otherwise unused row space actionable. Child controls have
    /// priority. Supply a screen-reader name for each row's action.
    #[must_use]
    pub fn with_row_action(mut self, name: impl Fn(&K) -> String + 'static) -> Self {
        self.action_name = Some(Box::new(name));
        self
    }

    /// Takes the most recent row activation. Actions handled inside a child
    /// are left to that child.
    pub fn take_activation(&mut self) -> Option<K> {
        self.activation.take()
    }

    /// Chooses a row and reveals it on layout. The containing list must
    /// itself have keyboard focus to send keys to the row.
    pub fn focus_key(&mut self, key: &K) -> bool {
        if !self.scroll_to(key, RowAlign::Center) {
            return false;
        }
        self.router.set_focused(Some(key.clone()));
        self.row_focus = self.action_name.is_some();
        true
    }

    /// Returns the stable key chosen for keyboard input.
    pub fn focused_key(&self) -> Option<&K> {
        self.router.focused()
    }

    fn hit(&self, p: Point) -> Option<&K> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        self.visible.iter().find(|k| {
            self.rows
                .get(*k)
                .is_some_and(|row| row.rect.contains_half_open(p))
        })
    }

    fn route(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let captured = self.router.captured().cloned();
        let focused = self.focused_key().cloned();
        let cancel = captured
            .as_ref()
            .is_some_and(|k| self.rows.get(k).is_some_and(|row| !row.visible));
        let mut items = Vec::new();
        for (key, row) in &mut self.rows {
            let rect = if row.visible {
                row.rect.intersection(&self.bounds).unwrap_or_default()
            } else if Some(key) == captured.as_ref()
                || (Some(key) == focused.as_ref() && e.pointer_position().is_none())
            {
                Rect::ZERO
            } else {
                continue;
            };
            items.push(RouteItem::leaf(key.clone(), rect, row.widget.as_mut()));
        }
        if cancel {
            if let Event::PointerUp {
                button, modifiers, ..
            } = *e
            {
                let release = Event::PointerUp {
                    pos: Point::new(-1., -1.),
                    button,
                    modifiers,
                };
                return self.router.route(self.id, &mut items, &release, c);
            }
        }
        self.router.route(self.id, &mut items, e, c)
    }

    fn reveal_focus(&mut self, c: &UiContext<'_>) {
        let Some(key) = self.focused_key().cloned() else {
            return;
        };
        let Some(row) = self.rows.get(&key) else {
            return;
        };
        if !row.visible {
            self.scroll_to(&key, RowAlign::Center);
            return;
        }
        let window = Size::new(self.bounds.right(), self.bounds.bottom());
        let rect = ring::within(row.widget.as_ref(), window, c).unwrap_or(row.rect);
        let room = c.theme.focus_width + c.theme.focus_offset;
        let view = self.bounds;
        let dy = if rect.y < view.y + room {
            rect.y - view.y - room
        } else {
            (rect.bottom() + room - view.bottom()).max(0.)
        };
        self.scroll.set_offset(0., self.scroll.offset_y + dy);
    }

    fn traverse(&mut self, e: &Event, back: bool, c: &UiContext<'_>) -> EventResponse {
        let own = c.is_focused(self.id);
        if !own && c.focused.is_some() {
            return EventResponse::IGNORED;
        }
        let current = self.focused_key().cloned().filter(|_| own);
        if let Some(k) = current.as_ref() {
            if let Some(row) = self.rows.get_mut(k) {
                let ctx = self.router.child_ctx(self.id, k, row.widget.id(), c);
                let response = row.widget.handle_event(e, &ctx);
                if response.handled && !response.release_focus {
                    self.reveal_focus(c);
                    return response;
                }
                row.widget.handle_event(
                    &Event::FocusLost,
                    &UiContext {
                        focused: None,
                        ..*c
                    },
                );
            }
        }
        let count = self.positions.keys().len();
        let i = current.as_ref().and_then(|k| self.positions.index(k));
        // Enter where the reader is. Tabbing into a history must not jump
        // from an unread entry to the beginning of the archive.
        let next = if i.is_none() {
            let edge = if back {
                self.visible.last()
            } else {
                self.visible.first()
            };
            edge.and_then(|key| self.positions.index(key))
        } else {
            ring::next(count, i, back, |_| true)
        };
        // Move past the edge of a focused row, but never scroll through
        // page after page of passive text looking for a control.
        if let Some(i) = next {
            let key = self.positions.keys()[i].clone();
            if !self.visible.contains(&key) {
                self.scroll_to(&key, if back { RowAlign::Start } else { RowAlign::End });
                self.layout(self.frame, c);
            }
        }
        let mut candidate = next;
        while let Some(i) = candidate {
            let key = &self.positions.keys()[i];
            let Some(row) = self.rows.get_mut(key).filter(|r| r.visible) else {
                break;
            };
            let entered = row.focusable && ring::enter(row.widget.as_mut(), row.rect, back, c);
            if entered || self.action_name.is_some() {
                self.router.set_focused(Some(key.clone()));
                self.row_focus = !entered;
                self.reveal_focus(c);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            candidate = ring::next(count, Some(i), back, |_| true);
        }
        self.router.set_focused(None);
        self.row_focus = false;
        EventResponse {
            release_focus: own,
            needs_repaint: own,
            ..EventResponse::IGNORED
        }
    }

    pub(super) fn input(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if !modifiers.alt && !modifiers.ctrl && !modifiers.meta {
                return self.traverse(e, modifiers.shift, c);
            }
        }
        let mut response = self.route(e, c);
        if response.request_focus {
            self.row_focus = false
        }
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = None;
                if !response.handled && self.action_name.is_some() {
                    if let Some(k) = self.hit(pos).cloned() {
                        self.pressed = Some(k.clone());
                        self.router.set_focused(Some(k));
                        self.row_focus = true;
                        return EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(k) = self.pressed.take() {
                    if !response.handled && self.hit(pos) == Some(&k) {
                        self.activation = Some(k);
                    }
                    response = response.merge(EventResponse::HANDLED_REPAINT);
                }
            }
            Event::FocusLost => self.pressed = None,
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if !response.handled && self.bounds.contains_half_open(pos) => {
                self.pressed = None;
                let out = self
                    .scroll
                    .apply_wheel(delta_x, delta_y, ScrollAxes::VERTICAL);
                report_wheel(out);
                if out.consumed_any() {
                    if self.router.captured().is_some() {
                        let cancel = Event::PointerUp {
                            pos: Point::new(-1., -1.),
                            button: MouseButton::Left,
                            modifiers: Default::default(),
                        };
                        response = response.merge(self.route(&cancel, c));
                    }
                    self.target = if self.at_end() {
                        self.positions
                            .keys()
                            .last()
                            .cloned()
                            .map(|k| (k, RowAlign::End))
                    } else {
                        None
                    };
                    response = response.merge(EventResponse::HANDLED_REPAINT);
                }
            }
            Event::KeyDown { key, .. } if c.is_focused(self.id) && !response.handled => {
                match key {
                    Key::Enter | Key::Character(' ')
                        if self.action_name.is_some() && self.focused_key().is_some() =>
                    {
                        self.activation = self.focused_key().cloned();
                    }
                    Key::Home | Key::End => {
                        let keys = self.positions.keys();
                        let end = key == Key::End;
                        let Some(k) = (if end { keys.last() } else { keys.first() }).cloned()
                        else {
                            return response;
                        };
                        self.router.set_focused(Some(k.clone()));
                        self.scroll_to(&k, if end { RowAlign::End } else { RowAlign::Start });
                    }
                    Key::ArrowDown | Key::ArrowUp if self.action_name.is_some() => {
                        let from = self.focused_key().and_then(|k| self.positions.index(k));
                        let Some(i) = ring::next(
                            self.positions.keys().len(),
                            from,
                            key == Key::ArrowUp,
                            |_| true,
                        ) else {
                            return response;
                        };
                        self.router
                            .set_focused(Some(self.positions.keys()[i].clone()));
                        self.row_focus = true;
                        if !self.visible.contains(&self.positions.keys()[i]) {
                            self.target = Some((
                                self.positions.keys()[i].clone(),
                                if key == Key::ArrowUp {
                                    RowAlign::Start
                                } else {
                                    RowAlign::End
                                },
                            ));
                        } else {
                            self.reveal_focus(c);
                        }
                    }
                    Key::PageDown | Key::PageUp | Key::ArrowDown | Key::ArrowUp => {
                        let step = if matches!(key, Key::PageDown | Key::PageUp) {
                            self.bounds.height
                        } else {
                            c.control_height()
                        };
                        let dy = if matches!(key, Key::PageUp | Key::ArrowUp) {
                            -step
                        } else {
                            step
                        };
                        self.scroll.set_offset(0., self.scroll.offset_y + dy);
                        if let Some(a) = self.positions.anchor(self.scroll.offset_y) {
                            self.router.set_focused(Some(a.key().clone()));
                        }
                    }
                    _ => return response,
                }
                response = response.merge(EventResponse::HANDLED_REPAINT);
            }
            _ => {}
        }
        response
    }

    pub(super) fn assist(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        for k in &self.visible {
            let Some(row) = self.rows.get_mut(k) else {
                continue;
            };
            if row.id == target
                && self.action_name.is_some()
                && matches!(action, AccessAction::Focus | AccessAction::Press)
            {
                if matches!(action, AccessAction::Press) {
                    self.activation = Some(k.clone());
                }
                self.router.set_focused(Some(k.clone()));
                self.row_focus = true;
                self.reveal_focus(c);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            if !row.actions.contains(&target) {
                continue;
            }
            let ctx = self.router.child_ctx(self.id, k, row.widget.id(), c);
            let result = row.widget.handle_accessibility_action(target, action, &ctx);
            if result.request_focus {
                self.router.set_focused(Some(k.clone()));
                self.row_focus = false;
                self.reveal_focus(c);
            }
            return result;
        }
        EventResponse::IGNORED
    }
}

pub(super) fn actions(node: &LayoutNode, view: Rect, out: &mut Vec<WidgetId>) {
    if node.bounds.intersection(&view).is_none()
        || node.semantics.as_ref().is_some_and(|s| s.states.disabled)
    {
        return;
    }
    if node.interactive
        || node
            .semantics
            .as_ref()
            .is_some_and(|s| s.actions.as_ref().is_some_and(|a| !a.is_empty()))
    {
        out.push(node.id);
    }
    for child in &node.children {
        actions(child, view, out)
    }
}
