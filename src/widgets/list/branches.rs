//! Rows that open to show others below them, as the messages of a conversation.
use super::*;
use crate::{IconName, Modifiers};

impl ListRowItem {
    /// Lets the row open to show others below it, and says whether it is open. The application
    /// adds and removes those rows: see [`List::take_toggle`].
    #[must_use]
    pub fn branch(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }
    /// Sets the row further in, below the last row that is less deep.
    #[must_use]
    pub fn at_depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }
}
impl List {
    /// Lets J and K move down and up like the arrows, as in many mail programs.
    #[must_use]
    pub fn with_letter_keys(mut self, enabled: bool) -> Self {
        self.letters = enabled;
        self
    }
    /// The row a person opened or closed, by its arrow or with Right and Left, and whether it
    /// should be open now. Answer with [`Self::set_items`].
    pub fn take_toggle(&mut self) -> Option<(String, bool)> {
        self.toggled.take()
    }
    /// Room at the start of each row for the arrow and the depth.
    pub(super) fn branch_room(&self, i: usize, ctx: &UiContext<'_>) -> f32 {
        if !self.branches {
            return 0.;
        }
        let s = ctx.theme.spacing;
        // A finger may also press the empty place of the mark beside it.
        let arrow = if ctx.compact && !self.accessories.mark_column {
            s.s8
        } else {
            s.s5
        };
        arrow + s.s4 * self.items[i].depth as f32
    }
    /// The arrow, with the edge of the row beside it for a finger.
    pub(super) fn arrow(&self, i: usize, ctx: &UiContext<'_>) -> Option<Rect> {
        self.items[i].expanded?;
        let body = self.body(i, ctx);
        let checks = if self.show_checks() {
            ctx.theme.spacing.s5 + ctx.theme.spacing.s2
        } else {
            0.
        };
        let room = ctx.theme.spacing.s3 + self.branch_room(i, ctx);
        let room = if ctx.compact {
            room.max(ctx.control_height())
        } else {
            room
        };
        Some(Rect::new(body.x + checks, body.y, room, body.height))
    }
    fn toggle(&mut self, i: usize) {
        let row = &self.items[i];
        self.toggled = row.expanded.map(|open| (row.id.clone(), !open));
    }
    /// Right opens a row and then goes into it, Left closes it or goes out to the row above.
    pub(super) fn branch_key(&mut self, key: Key, m: Modifiers) -> bool {
        if !self.branches || m != Modifiers::default() {
            return false;
        }
        let Some(i) = self.cursor() else {
            return false;
        };
        let row = &self.items[i];
        let to = match (key, row.expanded) {
            (Key::ArrowRight, Some(false)) | (Key::ArrowLeft, Some(true)) => {
                self.toggle(i);
                return true;
            }
            (Key::ArrowRight, Some(true)) => (i + 1..self.items.len())
                .take_while(|&j| self.items[j].depth > row.depth)
                .find(|&j| !self.items[j].disabled),
            (Key::ArrowLeft, _) => (0..i)
                .rev()
                .find(|&j| self.items[j].depth < row.depth && !self.items[j].disabled),
            _ => return false,
        };
        if let Some(to) = to {
            self.choose_one(to);
            self.rows.reveal(to);
        }
        to.is_some()
    }
    /// A press on an arrow opens the row and does not choose it.
    pub(super) fn branch_pointer(
        &mut self,
        e: &Event,
        ctx: &UiContext<'_>,
    ) -> Option<EventResponse> {
        if !self.branches {
            return None;
        }
        let pos = e.pointer_position()?;
        let hit = self
            .rows
            .hit(pos, &|i| !self.items[i].disabled)
            .filter(|&i| {
                self.arrow(i, ctx)
                    .is_some_and(|r| r.contains_half_open(pos))
            });
        match e {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                self.arrow_down = hit;
                hit?;
                self.rows.forget();
                Some(EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                })
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } => {
                let down = self.arrow_down.take()?;
                if hit == Some(down) {
                    self.toggle(down);
                }
                Some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
    pub(super) fn paint_arrow(&self, c: &mut Canvas<'_>, i: usize, ink: Color, t: &Theme, r: Rect) {
        let icon = match self.items[i].expanded {
            Some(true) => IconName::ChevronDown,
            _ => IconName::ChevronRight,
        };
        let side = t.spacing.s4;
        let at = Rect::new(
            r.x + t.spacing.s3 + self.items[i].depth as f32 * t.spacing.s4,
            r.center().y - side * 0.5,
            side,
            side,
        );
        crate::widgets::draw_icon(c, at, icon, t.input_border_width(), ink);
    }
}
