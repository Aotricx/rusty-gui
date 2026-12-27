//! Optional unread line and the action at the foot of a history.
use super::*;
use crate::{Button, FontWeight, Key, ReadingPosition, font};

pub(super) struct History<K> {
    pub(super) position: ReadingPosition<K>,
    divider: WidgetId,
    line: Rect,
    jump: Button,
    button: Rect,
    focused: bool,
    held: bool,
}

impl<K: Clone + Eq + Hash> WidgetList<K> {
    /// Enables opening at unread content, following the end and jumping back
    /// to it. Each list owns its own independent reading position.
    #[must_use]
    pub fn with_reading_position(mut self, position: ReadingPosition<K>) -> Self {
        self.history = Some(History {
            jump: Button::new(position.jump_label()).with_round(true),
            position,
            divider: WidgetId::next(),
            line: Rect::ZERO,
            button: Rect::ZERO,
            focused: false,
            held: false,
        });
        self
    }

    /// Current reading state, if this is a history.
    pub fn reading_position(&self) -> Option<&ReadingPosition<K>> {
        self.history.as_ref().map(|h| &h.position)
    }

    /// Supplies the read marker to a waiting history.
    pub fn resolve_unread(&mut self, key: Option<K>) {
        if let Some(h) = &mut self.history {
            h.position.resolve(key);
        }
    }

    /// Reports eligible new deliveries. Use [`Self::set_keys`] for page
    /// loads and edits without increasing the badge.
    pub fn arrived(&mut self, keys: impl IntoIterator<Item = K>) {
        if let Some(h) = &mut self.history {
            h.position.arrived(keys);
        }
    }

    /// Jumps to the last row and resumes following a history.
    pub fn jump_to_latest(&mut self) {
        if let Some(h) = &mut self.history {
            h.position.jump();
            h.focused = false;
            h.held = false;
        }
        if let Some(key) = self.positions.keys().last().cloned() {
            self.scroll_to(&key, RowAlign::End);
        }
    }

    pub(super) fn divider_height(&self, key: &K, c: &UiContext<'_>) -> f32 {
        if self.reading_position().and_then(ReadingPosition::divider) == Some(key) {
            c.theme.control_heights.md
        } else {
            0.
        }
    }

    pub(super) fn prepare_history(&mut self) {
        let Some(h) = &mut self.history else { return };
        h.line = Rect::ZERO;
        if self.bounds.is_empty() {
            return;
        }
        if let Some(key) = h.position.reveal(|k| self.positions.index(k).is_some()) {
            self.target = Some((key.clone(), RowAlign::Start));
        } else if self.target.is_none() && h.position.following() {
            self.target = self
                .positions
                .keys()
                .last()
                .cloned()
                .map(|k| (k, RowAlign::End));
        }
    }

    pub(super) fn footer_height(&self, c: &UiContext<'_>) -> f32 {
        let height = c.control_height() + c.theme.spacing.s2 * 2.;
        if self.history.is_some() && self.bounds.height >= height + c.control_height() {
            height
        } else {
            0.
        }
    }

    pub(super) fn history_layout(&mut self, c: &UiContext<'_>) -> Option<LayoutNode> {
        let end = self.at_end();
        let footer = self.footer_height(c);
        let view = self.bounds;
        let h = self.history.as_mut()?;
        h.button = Rect::ZERO;
        if view.is_empty() {
            return None;
        }
        h.position.observe(end);
        let gap = c.theme.spacing.s2;
        if end || footer == 0. {
            h.focused = false;
            h.held = false;
            return None;
        }
        let name = h.position.jump_label();
        if !h.held {
            h.jump.set_label(&name);
            let natural = Constraints::loose(Size::new(f32::INFINITY, view.height));
            if h.jump.measure(natural, c).width > view.width {
                match h.position.badge() {
                    0 => h.jump.set_label("↓ Latest"),
                    count => h.jump.set_label(&format!("↓ {count} new")),
                }
            }
        }
        let size = h.jump.measure(Constraints::loose(view.size()), c);
        h.button = Rect::new(
            view.center().x - size.width * 0.5,
            view.bottom() - gap - size.height,
            size.width,
            size.height,
        );
        self.bounds.height -= footer;
        self.visible.retain(|k| {
            self.positions
                .index(k)
                .is_some_and(|i| self.positions.top(i) - self.scroll.offset_y < self.bounds.height)
        });
        let ctx = h.context(self.id, c);
        let mut node = h.jump.layout(h.button, &ctx);
        if let Some(semantics) = &mut node.semantics {
            semantics.name = Some(name);
        }
        Some(node)
    }
}

impl<K: Eq + Hash> History<K> {
    pub(super) fn divider_node(
        &mut self,
        mut r: Rect,
        height: f32,
        c: &UiContext<'_>,
    ) -> LayoutNode {
        let edge = c.theme.spacing.s4.min(r.width * 0.25);
        r = Rect::new(r.x + edge, r.y, r.width - 2. * edge, height);
        self.line = r;
        LayoutNode::new(self.divider, "Unread", WidgetRole::Text, r)
            .with_semantics(Semantics::new(AccessRole::Separator).named("Unread"))
    }

    fn context<'a>(&self, id: WidgetId, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (self.focused && c.is_focused(id)).then(|| self.jump.id()),
            ..*c
        }
    }

    pub(super) fn paint_line(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let r = self.line;
        if r.is_empty() {
            return;
        }
        let t = c.theme;
        let size = t.type_scale.label;
        let weight = FontWeight::SemiBold;
        let half = font::measure_text("Unread", size, weight).width * 0.5 + t.spacing.s3;
        let width = (r.width * 0.5 - half).max(0.);
        for x in [r.x, r.right() - width] {
            canvas.fill_rect(
                Rect::new(x, r.center().y, width, t.border_width()),
                t.palette.muted,
            );
        }
        crate::widgets::line_label(canvas, r, "Unread", size, weight, t.palette.text, true);
    }

    pub(super) fn paint_jump(&self, id: WidgetId, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        if !self.button.is_empty() {
            self.jump.paint(canvas, &self.context(id, c));
        }
    }
}

impl<K: Clone + Eq + Hash> WidgetList<K> {
    pub(super) fn jump_event(&mut self, e: &Event, c: &UiContext<'_>) -> Option<EventResponse> {
        let h = self.history.as_mut()?;
        if h.button.is_empty() {
            return None;
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if h.focused && c.is_focused(self.id) {
                h.focused = false;
                if modifiers.shift {
                    return Some(EventResponse {
                        release_focus: true,
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    });
                }
                self.router.set_focused(None);
                return None;
            }
            if self.router.focused().is_none()
                && !modifiers.shift
                && (c.focused.is_none() || c.is_focused(self.id))
            {
                h.focused = true;
                return Some(EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                });
            }
            return None;
        }
        let inside = e
            .pointer_position()
            .is_some_and(|pos| h.button.contains_half_open(pos));
        if matches!(e, Event::PointerDown { .. }) {
            h.held = inside;
            h.focused = inside;
            if inside {
                self.router.set_focused(None);
            }
        }
        let held = h.held;
        if matches!(e, Event::FocusLost | Event::PointerUp { .. }) {
            h.held = false;
        }
        if matches!(e, Event::FocusLost) {
            h.focused = false;
        }
        let ctx = h.context(self.id, c);
        let result = h.jump.handle_event(e, &ctx);
        if h.jump.was_clicked() {
            self.jump_to_latest();
            return Some(result);
        }
        if held && e.pointer_position().is_some() {
            return Some(EventResponse {
                handled: true,
                ..result
            });
        }
        Some(result)
    }

    pub(super) fn jump_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> Option<EventResponse> {
        let h = self.history.as_mut()?;
        if h.button.is_empty() || h.jump.id() != target {
            return None;
        }
        let ctx = h.context(self.id, c);
        let result = h.jump.handle_accessibility_action(target, action, &ctx);
        h.focused = result.request_focus;
        if h.focused {
            self.router.set_focused(None);
        }
        if h.jump.was_clicked() {
            self.jump_to_latest();
        }
        Some(result)
    }
}
