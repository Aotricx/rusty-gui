//! Row actions with reserved space, keyboard access and a touch presentation.
use super::button::{animate, fast_animation};
use crate::{
    AccessAction, Animated, Canvas, Constraints, Event, EventResponse, LayoutNode, Rect, RouteItem,
    Router, Size, TouchPhase, UiContext, Widget, WidgetId, WidgetRole,
};

/// Where a row reserves room for its actions.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum ActionPlacement {
    /// At the right edge, moving below when the body would have less than a control's width.
    #[default]
    Trailing,
    /// Below the content, aligned to the right.
    Below,
}

/// A row that shows commands on hover and keyboard focus. Compact layouts
/// always show them. Give the commands their natural width, e.g. a [Row](super::Row)
/// of icon buttons. Use [shared](crate::shared) to read each button.
pub struct RevealActions<W, A> {
    id: WidgetId,
    /// The selectable or interactive row body.
    pub content: W,
    /// The command or group of commands.
    pub actions: A,
    placement: ActionPlacement,
    bounds: Rect,
    rects: [Rect; 2],
    nested: [bool; 2],
    stops: [bool; 2],
    router: Router<usize>,
    hovered: bool,
    direct: bool,
    pinned: bool,
    keyboard: bool,
    compact: bool,
    overlay: bool,
    fade: Animated<f32>,
}
impl<W: Widget, A: Widget> RevealActions<W, A> {
    /// Reserve space at the trailing edge even while the commands are hidden.
    pub fn new(content: W, actions: A) -> Self {
        Self {
            id: WidgetId::next(),
            content,
            actions,
            placement: ActionPlacement::Trailing,
            bounds: Rect::ZERO,
            rects: [Rect::ZERO; 2],
            nested: [false; 2],
            stops: [false; 2],
            router: Router::new(),
            hovered: false,
            direct: false,
            pinned: false,
            keyboard: false,
            compact: false,
            overlay: false,
            fade: fast_animation(0.),
        }
    }
    /// Place commands beside or below the content.
    #[must_use]
    pub fn with_placement(mut self, placement: ActionPlacement) -> Self {
        self.placement = placement;
        self
    }
    /// Keep commands visible while a confirmation or an external menu owns focus.
    pub fn set_pinned(&mut self, pinned: bool) {
        self.pinned = pinned;
        self.fade.snap_to(f32::from(self.is_revealed()));
    }
    /// Whether the commands are revealed, independent of fade progress.
    #[must_use]
    pub fn is_revealed(&self) -> bool {
        self.pinned
            || self.overlay
            || self.compact
            || self.direct
            || self.hovered
            || self.keyboard
            || self.router.captured() == Some(&1)
    }
    fn plan(&self, max: Size, c: &UiContext<'_>) -> (Size, Size, f32, bool) {
        let actions = self.actions.measure(Constraints::loose(max), c);
        let gap = if actions.width > 0. && actions.height > 0. {
            c.theme.spacing.touch_gap
        } else {
            0.
        };
        let below = gap > 0.
            && (self.placement == ActionPlacement::Below
                || max.width - actions.width - gap < c.control_height());
        let room = if below {
            Size::new(max.width, (max.height - actions.height - gap).max(0.))
        } else {
            Size::new((max.width - actions.width - gap).max(0.), max.height)
        };
        let body = self.content.measure(Constraints::loose(room), c);
        (body, actions, gap, below)
    }
    fn child<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        let focused = self.router.focused().map(|&i| {
            if i == 0 {
                self.content.id()
            } else {
                self.actions.id()
            }
        });
        self.router.paint_ctx(self.id, focused, c)
    }
}
fn focusable(n: &LayoutNode) -> bool {
    n.interactive && n.focus.tab_index >= 0 || n.children.iter().any(focusable)
}
impl<W: Widget, A: Widget> Widget for RevealActions<W, A> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.fade.active() || self.content.wants_tick() || self.actions.wants_tick()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let (body, a, gap, below) = self.plan(Size::new(l.max_width, l.max_height), c);
        l.constrain(if below {
            Size::new(body.width.max(a.width), body.height + gap + a.height)
        } else {
            Size::new(body.width + gap + a.width, body.height.max(a.height))
        })
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.compact = c.compact;
        self.keyboard = c.is_focus_visible(self.id);
        let (body, a, gap, below) = self.plan(r.size(), c);
        let h = if below {
            body.height
        } else {
            body.height.max(a.height).min(r.height)
        };
        self.rects = [
            Rect::new(
                r.x,
                r.y + (h - body.height) * 0.5,
                if below {
                    r.width
                } else {
                    (r.width - a.width - gap).max(0.)
                },
                body.height,
            ),
            Rect::new(
                r.right() - a.width,
                if below {
                    r.y + h + gap
                } else {
                    r.y + (h - a.height) * 0.5
                },
                a.width,
                a.height,
            ),
        ];
        let ctx = self.child(c);
        let body = self.content.layout(self.rects[0], &ctx);
        let actions = self.actions.layout(self.rects[1], &ctx);
        self.overlay = actions.has_overlay(true);
        self.nested = [!body.interactive, !actions.interactive];
        self.stops = [focusable(&body), focusable(&actions)];
        if self.keyboard
            || self.overlay
            || self.compact
            || c.theme.motion.reduced
            || !self.fade.active()
        {
            self.fade.snap_to(f32::from(self.is_revealed()));
        }
        // Assistive technology can discover commands without synthesizing a hover.
        LayoutNode::new(self.id, "Row", WidgetRole::Container, r).with_children(vec![body, actions])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let ctx = self.child(c);
        self.content.paint(canvas, &ctx);
        let opacity = if c.is_focus_visible(self.id) || self.overlay || self.pinned || c.compact {
            1.
        } else {
            self.fade.value()
        };
        if opacity >= 1. {
            self.actions.paint(canvas, &ctx);
        } else if opacity > 0. {
            canvas.draw_with_opacity(
                self.rects[1].inflate(c.theme.spacing.s1),
                opacity,
                |layer| self.actions.paint(layer, &ctx),
            );
        }
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        let ctx = self.child(c);
        if self.router.focused() == Some(&1) {
            self.actions.ime_cursor_rect(&ctx)
        } else {
            self.content.ime_cursor_rect(&ctx)
        }
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let ctx = self.child(c);
        let mut result = self.actions.handle_accessibility_action(id, action, &ctx);
        let command = super::claimed(&result);
        if !command {
            result = self.content.handle_accessibility_action(id, action, &ctx);
        }
        if result.request_focus {
            self.router.set_focused(Some(usize::from(command)));
            self.keyboard = true;
            self.fade.snap_to(1.);
        }
        result
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let was = self.is_revealed();
        self.keyboard = c.is_focus_visible(self.id);
        match *e {
            Event::PointerMove(p) | Event::PointerDown { pos: p, .. } => {
                self.hovered = self.bounds.contains_half_open(p);
                self.direct = false;
                self.keyboard &= matches!(e, Event::PointerMove(_));
            }
            Event::Touch {
                phase: TouchPhase::Started,
                pos,
                ..
            } => self.direct = self.bounds.contains_half_open(pos),
            Event::FocusLost => {
                self.hovered = false;
                self.direct = false;
                self.keyboard = false;
                self.router.set_focused(None);
            }
            _ => {}
        }
        let mut result = if self.overlay {
            self.actions.handle_event(e, &self.child(c))
        } else {
            let mut items = [
                RouteItem::leaf(0, self.rects[0], &mut self.content),
                RouteItem::leaf(1, self.rects[1], &mut self.actions),
            ];
            for (i, item) in items.iter_mut().enumerate() {
                item.nested = self.nested[i];
                item.focusable = self.stops[i];
            }
            self.router.route(self.id, &mut items, e, c)
        };
        if matches!(e, Event::KeyDown { .. }) {
            self.keyboard = self.router.focused().is_some();
        }
        let shown = self.is_revealed();
        let instant = self.keyboard
            || self.direct
            || self.compact
            || self.overlay
            || matches!(
                e,
                Event::FocusLost | Event::KeyDown { .. } | Event::PointerDown { .. }
            );
        result.needs_repaint |= shown != was;
        result.merge(animate(&mut self.fade, f32::from(shown), e, c, instant))
    }
}
