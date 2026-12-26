//! Recursive split-pane workspace widget with drag resizing and pane maximize/restore.
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, Key,
    LayoutNode, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    input::{CursorIcon, ring},
    layout_engine::{Axis, SplitSpec, solve_split_rects},
};
use std::collections::HashMap;

enum Tree {
    Pane(WidgetId),
    Split {
        id: WidgetId,
        spec: SplitSpec,
        children: Box<[Tree; 2]>,
    },
}
impl Tree {
    fn first(&self) -> WidgetId {
        match self {
            Self::Pane(id) => *id,
            Self::Split { children, .. } => children[0].first(),
        }
    }
    fn find(&mut self, target: WidgetId) -> Option<&mut Self> {
        match self {
            Self::Pane(id) if *id == target => Some(self),
            Self::Split { id, .. } if *id == target => Some(self),
            Self::Split { children, .. } => children.iter_mut().find_map(|node| node.find(target)),
            _ => None,
        }
    }
    fn remove(&mut self, target: WidgetId) -> bool {
        if let Self::Split { children, .. } = self {
            for i in 0..2 {
                if matches!(children[i],Self::Pane(id) if id==target) {
                    *self = std::mem::replace(&mut children[1 - i], Self::Pane(target));
                    return true;
                }
                if children[i].remove(target) {
                    return true;
                }
            }
        }
        false
    }
    fn minimum(&mut self, leaf: Size, thickness: f32) -> Size {
        match self {
            Self::Pane(_) => leaf,
            Self::Split { spec, children, .. } => {
                let a = spec.axis;
                let x = children[0].minimum(leaf, thickness);
                let y = children[1].minimum(leaf, thickness);
                spec.min_first = a.main_size(x);
                spec.min_second = a.main_size(y);
                spec.divider_thickness = thickness;
                a.pack_size(
                    spec.min_first + spec.min_second + thickness,
                    a.cross_size(x).max(a.cross_size(y)),
                )
            }
        }
    }
    fn arrange(&self, r: Rect, panes: &mut Vec<(WidgetId, Rect)>, handles: &mut Vec<Handle>) {
        match self {
            Self::Pane(id) => panes.push((*id, r)),
            Self::Split { id, spec, children } => {
                if let Ok((left, divider, right)) = solve_split_rects(spec, r) {
                    handles.push(Handle {
                        id: *id,
                        axis: spec.axis,
                        area: r,
                        rect: divider,
                    });
                    children[0].arrange(left, panes, handles);
                    children[1].arrange(right, panes, handles);
                }
            }
        }
    }
}
#[derive(Clone, Copy)]
struct Handle {
    id: WidgetId,
    axis: Axis,
    area: Rect,
    rect: Rect,
}
impl Handle {
    fn cursor(self) -> CursorIcon {
        if self.axis == Axis::Horizontal {
            CursorIcon::ResizeEW
        } else {
            CursorIcon::ResizeNS
        }
    }
}
/// A recursive split workspace. Pane identifiers are the hosted widget IDs.
/// Tab goes to the pane first, which may move inside or use the key, as an editor or a terminal
/// does. Control and Tab always go on to the next pane or divider.
/// Splits retain both widgets when maximized or restored.
pub struct PaneGrid {
    id: WidgetId,
    root: Tree,
    widgets: HashMap<WidgetId, Box<dyn Widget>>,
    minimum: Size,
    bounds: Rect,
    panes: Vec<(WidgetId, Rect)>,
    /// The panes that hold controls and are none themselves.
    nested: Vec<WidgetId>,
    handles: Vec<Handle>,
    maximized: Option<WidgetId>,
    focused: Option<WidgetId>,
    hover: Option<WidgetId>,
    /// Pane the pointer was last over, which is owed a move when the pointer leaves it.
    pointed: Option<WidgetId>,
    captured: Option<WidgetId>,
    drag: Option<(Handle, Point)>,
}
impl PaneGrid {
    /// Starts with a single pane.
    pub fn new(child: impl Widget + 'static) -> Self {
        let id = child.id();
        Self {
            id: WidgetId::next(),
            root: Tree::Pane(id),
            widgets: HashMap::from([(id, Box::new(child) as Box<dyn Widget>)]),
            minimum: Size::ZERO,
            bounds: Rect::ZERO,
            panes: vec![],
            nested: vec![],
            handles: vec![],
            maximized: None,
            focused: None,
            hover: None,
            pointed: None,
            captured: None,
            drag: None,
        }
    }
    /// Applies an additional per-pane minimum when space permits.
    #[must_use]
    pub fn with_minimum(mut self, size: Size) -> Self {
        self.minimum = size;
        self
    }
    /// First leaf in display order.
    pub fn first_pane(&self) -> WidgetId {
        self.root.first()
    }
    /// Splits a pane in half and returns the new trailing pane ID.
    pub fn split(
        &mut self,
        pane: WidgetId,
        axis: Axis,
        child: impl Widget + 'static,
    ) -> Option<WidgetId> {
        let id = child.id();
        if !self.widgets.contains_key(&pane) || self.widgets.contains_key(&id) {
            return None;
        }
        let node = self.root.find(pane)?;
        *node = Tree::Split {
            id: WidgetId::next(),
            spec: SplitSpec {
                axis,
                ..SplitSpec::horizontal(0.5)
            },
            children: Box::new([Tree::Pane(pane), Tree::Pane(id)]),
        };
        self.widgets.insert(id, Box::new(child));
        self.reset();
        Some(id)
    }
    /// Removes a pane, promoting its sibling. The final pane cannot be closed.
    pub fn close(&mut self, pane: WidgetId) -> bool {
        if !self.root.remove(pane) {
            return false;
        }
        self.widgets.remove(&pane);
        self.reset();
        true
    }
    fn reset(&mut self) {
        self.maximized = None;
        self.focused = None;
        self.hover = None;
        self.pointed = None;
        self.captured = None;
        self.drag = None;
        self.panes.clear();
        self.handles.clear();
    }
    /// Maximizes one pane or restores the split layout if already maximized.
    pub fn toggle_maximize(&mut self, pane: WidgetId) {
        if self.widgets.contains_key(&pane) {
            let restore = self.maximized == Some(pane);
            self.reset();
            self.maximized = (!restore).then_some(pane);
            self.focused = Some(pane);
        }
    }
    /// Bounds of a currently visible pane after layout.
    pub fn pane_bounds(&self, id: WidgetId) -> Option<Rect> {
        self.panes
            .iter()
            .find_map(|&(key, r)| (key == id).then_some(r))
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        if c.is_focused(self.id) {
            UiContext {
                focused: self.focused,
                ..*c
            }
        } else {
            *c
        }
    }
    fn resize(&mut self, h: Handle, pos: Point, c: &UiContext<'_>) {
        if let Some(Tree::Split { spec, .. }) = self.root.find(h.id) {
            if spec.drag_to(h.area, pos).is_ok() {
                self.layout(self.bounds, c);
            }
        }
    }
}
impl Widget for PaneGrid {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        l.constrain(Size::new(c.theme.spacing.s8 * 12., c.theme.spacing.s8 * 8.))
    }
    fn wants_tick(&self) -> bool {
        self.panes
            .iter()
            .any(|(id, _)| self.widgets.get(id).is_some_and(|w| w.wants_tick()))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, c);
        }
        let ctx = self.context(c);
        let mut claim = None;
        for (id, _) in &self.panes {
            if let Some(w) = self.widgets.get_mut(id) {
                let response = w.handle_accessibility_action(target, action, &ctx);
                if super::claimed(&response) {
                    claim = Some((*id, response));
                    break;
                }
            }
        }
        let Some((id, mut response)) = claim else {
            return EventResponse::IGNORED;
        };
        if response.request_focus {
            let previous = self.focused.replace(id);
            self.blur(previous, c, &mut response);
        }
        response
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.nested.clear();
        self.panes.clear();
        self.handles.clear();
        let thickness = if c.compact {
            c.control_height()
        } else {
            c.theme.control_heights.xs
        };
        if let Some(id) = self.maximized {
            self.panes.push((id, r));
        } else {
            self.root.minimum(
                Size::new(
                    self.minimum.width.max(thickness),
                    self.minimum.height.max(thickness),
                ),
                thickness,
            );
            self.root.arrange(r, &mut self.panes, &mut self.handles);
        }
        let ctx = self.context(c);
        let mut root = LayoutNode::new(self.id, "PaneGrid", WidgetRole::Container, r);
        for &(id, bounds) in &self.panes {
            if let Some(w) = self.widgets.get_mut(&id) {
                let node = w.layout(bounds, &ctx);
                if !node.interactive {
                    self.nested.push(id);
                }
                root.children.push(node);
            }
        }
        for h in &self.handles {
            root.children.push(
                LayoutNode::new(h.id, "Resize", WidgetRole::Control, h.rect)
                    .with_semantics(
                        // A divider is dragged; it has nothing to press.
                        Semantics::new(AccessRole::Button)
                            .named("Resize")
                            .with_actions(&[]),
                    )
                    .with_contrast(c.theme.palette.muted, c.theme.palette.bg, true),
            );
        }
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let ctx = self.context(c);
        let t = c.theme;
        for (id, _) in &self.panes {
            self.widgets[id].paint(canvas, &ctx);
        }
        for h in &self.handles {
            let axis = h.axis;
            let width = if self.hover == Some(h.id) || self.drag.is_some_and(|(d, _)| d.id == h.id)
            {
                t.spacing.s1
            } else {
                t.focus_width
            };
            let length = t.spacing.s6.min(axis.cross_size(h.rect.size()));
            let main = axis.main_origin(h.rect) + (axis.main_size(h.rect.size()) - width) * 0.5;
            let cross = axis.cross_origin(h.rect) + (axis.cross_size(h.rect.size()) - length) * 0.5;
            let grip = axis.pack_rect(main, cross, width, length);
            let corners = CornerRadii::all(t.radii.pill);
            canvas.fill_rounded_rect(grip, corners, t.palette.muted);
            if c.is_focus_visible(self.id) && self.focused == Some(h.id) {
                canvas.draw_focus_ring(
                    grip,
                    corners,
                    t.focus_width,
                    t.focus_offset,
                    t.palette.focus,
                );
                // Only the grip gets a ring, but a screen reader looks for the whole divider.
                ring::note(h.rect);
            }
        }
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.widgets
            .get(&self.focused?)?
            .ime_cursor_rect(&self.context(c))
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let previous = self.focused;
        let mut response = self.route(e, c);
        self.blur(previous, c, &mut response);
        response
    }
}
impl PaneGrid {
    /// Tells the pane focus moved away from.
    fn blur(&mut self, previous: Option<WidgetId>, c: &UiContext<'_>, result: &mut EventResponse) {
        let Some(old) = previous.filter(|&old| self.focused != Some(old)) else {
            return;
        };
        let ctx = UiContext {
            focused: self.focused,
            ..*c
        };
        if let Some(w) = self.widgets.get_mut(&old) {
            let response = w.handle_event(&Event::FocusLost, &ctx);
            result.needs_repaint |= response.needs_repaint;
            result.request_tick |= response.request_tick;
        }
    }
    fn route(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let ctx = self.context(c);
        if matches!(e, Event::FocusLost | Event::Resize(_) | Event::Tick { .. }) {
            if matches!(e, Event::FocusLost) {
                self.drag = None;
                self.captured = None;
                self.hover = None;
                self.pointed = None;
            }
            let mut response = EventResponse::IGNORED;
            for (id, _) in &self.panes {
                if let Some(w) = self.widgets.get_mut(id) {
                    response = response.merge(w.handle_event(e, &ctx));
                }
            }
            // The keyboard went to a neighbour. Tab comes back to the first pane.
            let gone = c.focused.is_some_and(|id| id != self.id);
            if gone && matches!(e, Event::FocusLost) {
                self.focused = None;
            }
            return response;
        }
        if let (
            Some((h, grab)),
            Event::PointerMove(pos)
            | Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            },
        ) = (self.drag, e)
        {
            self.resize(h, Point::new(pos.x - grab.x, pos.y - grab.y), c);
            if matches!(e, Event::PointerUp { .. }) {
                self.drag = None;
            }
            return EventResponse {
                cursor: Some(h.cursor()),
                ..EventResponse::HANDLED_REPAINT
            };
        }
        if let Event::KeyDown { key, modifiers, .. } = *e {
            if c.is_focused(self.id) {
                if key == Key::Tab {
                    // The pane goes through its own parts first, and an editor or a terminal
                    // uses the key. With control it always leaves the pane.
                    let mut inner = EventResponse::IGNORED;
                    if !modifiers.ctrl {
                        if let Some(w) = self.focused.and_then(|id| self.widgets.get_mut(&id)) {
                            inner = w.handle_event(e, &ctx);
                            if inner.handled {
                                return inner;
                            }
                        }
                    }
                    let ids: Vec<_> = self
                        .panes
                        .iter()
                        .map(|(id, _)| *id)
                        .chain(self.handles.iter().map(|h| h.id))
                        .collect();
                    let current = ids.iter().position(|&id| Some(id) == self.focused);
                    let back = modifiers.shift;
                    let next = ring::next(ids.len(), current, back, |i| {
                        let Some(&(id, at)) = self.panes.get(i) else {
                            return true;
                        };
                        let nested = self.nested.contains(&id);
                        let pane = self.widgets.get_mut(&id).filter(|_| nested);
                        pane.is_none_or(|w| ring::enter(w.as_mut(), at, back, c))
                    });
                    self.focused = next.map(|i| ids[i]);
                    return if self.focused.is_some() {
                        inner.release_focus = false;
                        inner.merge(EventResponse::HANDLED_REPAINT)
                    } else {
                        inner
                    };
                }
                if let Some(h) = self
                    .handles
                    .iter()
                    .copied()
                    .find(|h| Some(h.id) == self.focused)
                {
                    let mut pos = h.rect.center();
                    let step = c.theme.spacing.s2;
                    match (key, h.axis) {
                        (Key::ArrowLeft, Axis::Horizontal) => pos.x -= step,
                        (Key::ArrowRight, Axis::Horizontal) => pos.x += step,
                        (Key::ArrowUp, Axis::Vertical) => pos.y -= step,
                        (Key::ArrowDown, Axis::Vertical) => pos.y += step,
                        (Key::Home, _) => pos = Point::new(h.area.x, h.area.y),
                        (Key::End, _) => pos = Point::new(h.area.right(), h.area.bottom()),
                        _ => return EventResponse::IGNORED,
                    }
                    self.resize(h, pos, c);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        let pos = e.pointer_position();
        let handle = pos.and_then(|p| {
            self.handles
                .iter()
                .copied()
                .find(|h| h.rect.contains_half_open(p))
        });
        let mut result = EventResponse::IGNORED;
        if matches!(e, Event::PointerMove(_)) {
            let hover = handle.map(|h| h.id);
            result.needs_repaint = self.hover != hover;
            self.hover = hover;
            let over = self.captured.or_else(|| {
                let p = pos.filter(|_| handle.is_none())?;
                self.panes
                    .iter()
                    .find_map(|&(id, r)| r.contains_half_open(p).then_some(id))
            });
            if self.pointed != over {
                if let Some(w) = self.pointed.and_then(|id| self.widgets.get_mut(&id)) {
                    result = result.merge(w.handle_event(e, &ctx));
                }
                self.pointed = over;
            }
        }
        if let Some(h) = handle.filter(|_| self.captured.is_none()) {
            if let Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } = *e
            {
                let center = h.rect.center();
                self.drag = Some((h, Point::new(pos.x - center.x, pos.y - center.y)));
                self.focused = Some(h.id);
                return EventResponse {
                    cursor: Some(h.cursor()),
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            result.cursor = Some(h.cursor());
            return result;
        }
        let id = self.captured.or_else(|| match pos {
            Some(p) => self
                .panes
                .iter()
                .find_map(|&(id, r)| r.contains_half_open(p).then_some(id)),
            None => self.focused,
        });
        if matches!(e, Event::PointerUp { .. }) {
            self.captured = None;
        }
        if let Some(id) = id {
            if let Some(w) = self.widgets.get_mut(&id) {
                result = result.merge(w.handle_event(e, &ctx));
                if result.request_focus {
                    self.focused = Some(id);
                }
                if result.handled && matches!(e, Event::PointerDown { .. }) {
                    self.captured = Some(id);
                }
            }
        }
        result
    }
}
