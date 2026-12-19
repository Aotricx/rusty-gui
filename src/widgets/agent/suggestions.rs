//! Horizontally scrolling row of prompt suggestion chips.

use super::chat_kit::{Targets, gap, part_action, state_fill, text_in, text_w};
use crate::{
    AccessAction, AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, Key, LayoutNode, OverlapPolicy, Rect, Semantics, Size, UiContext, Widget, WidgetId,
    WidgetRole, widget::keyboard_action,
};

/// A single row of suggestion chips with one tab stop and roving arrow-key focus.
///
/// The row scrolls horizontally (wheel, trackpad, or by moving keyboard focus onto a clipped
/// chip). Activating a chip queues its text for [`Self::take_selected`].
#[derive(Debug)]
pub struct Suggestions {
    id: WidgetId,
    items: Vec<String>,
    targets: Targets,
    bounds: Rect,
    offset: f32,
    content: f32,
    selected: Option<String>,
}

impl Suggestions {
    /// Creates a row from suggestion texts.
    #[must_use]
    pub fn new(items: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            id: WidgetId::next(),
            items: items.into_iter().map(Into::into).collect(),
            targets: Targets::default(),
            bounds: Rect::ZERO,
            offset: 0.,
            content: 0.,
            selected: None,
        }
    }
    /// Takes the text of the most recently activated chip.
    pub fn take_selected(&mut self) -> Option<String> {
        self.selected.take()
    }
    /// Current horizontal scroll offset.
    #[must_use]
    pub fn scroll_offset(&self) -> f32 {
        self.offset
    }
    /// Index of the keyboard-focused chip.
    #[must_use]
    pub fn active(&self) -> Option<usize> {
        self.targets.current()
    }

    fn widths(&self, ctx: &UiContext<'_>) -> Vec<f32> {
        let h = ctx.control_height();
        self.items
            .iter()
            .map(|t| {
                (text_w(t, ctx.theme.type_scale.label, FontWeight::Medium)
                    + 2. * ctx.theme.spacing.s3)
                    .max(h)
            })
            .collect()
    }
    fn place(&mut self, ctx: &UiContext<'_>) {
        let h = ctx.control_height();
        let g = if ctx.compact {
            gap(ctx)
        } else {
            ctx.theme.spacing.s2
        };
        let widths = self.widths(ctx);
        self.content = widths.iter().sum::<f32>() + g * widths.len().saturating_sub(1) as f32;
        let max = (self.content - self.bounds.width).max(0.);
        self.offset = self.offset.clamp(0., max);
        let y = self.bounds.y + (self.bounds.height - h).max(0.) * 0.5;
        let mut x = self.bounds.x - self.offset;
        let mut rects = Vec::new();
        for w in widths {
            rects.push(Rect::new(x, y, w, h));
            x += w + g;
        }
        let n = rects.len();
        self.targets.set(rects, vec![true; n]);
    }
    fn reveal(&mut self, i: usize, ctx: &UiContext<'_>) {
        if let Some(r) = self.targets.rects.get(i).copied() {
            if r.x < self.bounds.x {
                self.offset -= self.bounds.x - r.x;
            } else if r.right() > self.bounds.right() {
                self.offset += r.right() - self.bounds.right();
            }
            self.place(ctx);
        }
    }
}

impl Widget for Suggestions {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let g = if ctx.compact {
            gap(ctx)
        } else {
            ctx.theme.spacing.s2
        };
        let w = self.widths(ctx);
        let total = w.iter().sum::<f32>() + g * w.len().saturating_sub(1) as f32;
        c.constrain(Size::new(total, ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.place(ctx);
        let p = &ctx.theme.palette;
        let nodes = (0..self.items.len())
            .filter(|&i| {
                let q = self.targets.rects[i];
                q.right() > r.x && q.x < r.right()
            })
            .map(|i| {
                let fill = state_fill(
                    ctx,
                    self.targets.hover == Some(i),
                    self.targets.pressed == Some(i),
                    false,
                );
                let bg = if fill.a == 0 { p.surface_sunken } else { fill };
                LayoutNode::new(
                    self.targets.ids[i],
                    &self.items[i],
                    WidgetRole::Control,
                    self.targets.rects[i],
                )
                .with_semantics(Semantics::new(AccessRole::Button).named(self.items[i].clone()))
                .with_contrast(p.text, bg, false)
            })
            .collect();
        LayoutNode::new(self.id, "Suggestions", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Toolbar).named("Suggestions"))
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.pill);
        c.push_clip(self.bounds.inflate(t.focus_width + t.focus_offset));
        for (i, text) in self.items.iter().enumerate() {
            let r = self.targets.rects[i];
            if r.right() < self.bounds.x - t.spacing.s8 || r.x > self.bounds.right() + t.spacing.s8
            {
                continue;
            }
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                false,
            );
            c.fill_rounded_rect(r, radii, p.surface_sunken);
            if fill.a != 0 {
                c.fill_rounded_rect(r, radii, fill);
            }
            c.stroke_rounded_rect(
                r,
                radii,
                t.focus_width * 0.5,
                if self.targets.hover == Some(i) {
                    p.border_strong
                } else {
                    p.border_subtle
                },
            );
            text_in(
                c,
                r,
                text,
                t.type_scale.label,
                FontWeight::Medium,
                p.text,
                true,
            );
            self.targets.ring(c, i, radii, self.id, ctx);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.bounds.contains_half_open(pos) => {
                let d = if delta_x != 0. { delta_x } else { delta_y };
                let old = self.offset;
                self.offset += d;
                self.place(ctx);
                return if old != self.offset {
                    EventResponse::HANDLED_REPAINT
                } else {
                    EventResponse::IGNORED
                };
            }
            Event::PointerMove(p) | Event::PointerDown { pos: p, .. }
                if !self.bounds.contains_half_open(p) =>
            {
                if let Event::PointerMove(_) = e {
                    // Leaving the row clears hover.
                    let had = self.targets.hover.take().is_some();
                    return EventResponse {
                        needs_repaint: had,
                        ..EventResponse::IGNORED
                    };
                }
                return EventResponse::IGNORED;
            }
            Event::KeyDown { key: Key::Tab, .. } => return EventResponse::IGNORED,
            _ => {}
        }
        let before = self.targets.current();
        let (r, act) = self.targets.handle(e, self.id, ctx, true);
        if let Some(i) = act {
            self.selected = Some(self.items[i].clone());
        }
        let after = self.targets.current();
        if after != before {
            if let Some(i) = after {
                self.reveal(i, ctx);
            }
        }
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.targets.index_of(target) {
            self.targets.active = Some(i);
            let c = self.targets.rects[i].center();
            return part_action(self, c, action, ctx);
        }
        keyboard_action(self, target, action, ctx)
    }
}
