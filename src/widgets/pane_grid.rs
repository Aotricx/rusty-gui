//! Recursive split-pane workspace widget with drag resizing and pane maximize/restore.
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget,
    WidgetId, WidgetRole,
    input::{CursorIcon, ring},
    layout_engine::{Axis, Limits, SplitSpec, solve_split_rects},
};
use std::collections::HashMap;

#[derive(Clone, Copy, Default)]
struct Options {
    limits: Option<Limits>,
    pixels: [Option<f32>; 2],
}
fn index(axis: Axis) -> usize {
    usize::from(axis == Axis::Vertical)
}

struct Plan {
    limits: Limits,
    // A request travels through perpendicular splits up to the first
    // divider that can change the requested dimension.
    requested: [Option<(WidgetId, f32)>; 2],
}
#[derive(Clone, Copy)]
struct Range {
    max: [f32; 2],
    requested: Option<(WidgetId, bool, f32)>,
}
impl Range {
    fn resolve(self, mut spec: SplitSpec, r: Rect) -> SplitSpec {
        let usable = (spec.axis.main_size(r.size()) - spec.divider_thickness).max(0.);
        // A maximum on one side becomes a minimum on the other side. If
        // both maxima together leave a gap, fill the grid and report it.
        if usable <= self.max[0] + self.max[1] && usable >= spec.min_first + spec.min_second {
            spec.min_first = spec.min_first.max(usable - self.max[1]);
            spec.min_second = spec.min_second.max(usable - self.max[0]);
        }
        if let Some((_, trailing, px)) = self.requested {
            if usable > 0. {
                let fraction = (px / usable).min(1.);
                spec.ratio = if trailing { 1. - fraction } else { fraction };
            }
        }
        spec
    }
}

enum Tree {
    Pane(WidgetId),
    Split {
        id: WidgetId,
        spec: SplitSpec,
        range: Range,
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
    fn plan(
        &mut self,
        options: &HashMap<WidgetId, Options>,
        fallback: Size,
        thickness: f32,
    ) -> Plan {
        match self {
            Self::Pane(id) => {
                let opts = options.get(id).copied().unwrap_or_default();
                let mut limits = opts.limits.unwrap_or(Limits {
                    min: fallback,
                    ..Limits::NONE
                });
                limits.min.width = limits.min.width.max(thickness);
                limits.min.height = limits.min.height.max(thickness);
                limits.max.width = limits.max.width.max(limits.min.width);
                limits.max.height = limits.max.height.max(limits.min.height);
                Plan {
                    limits,
                    requested: opts.pixels.map(|px| px.map(|n| (*id, n))),
                }
            }
            Self::Split {
                spec,
                range,
                children,
                ..
            } => {
                let a = spec.axis;
                let x = children[0].plan(options, fallback, thickness);
                let y = children[1].plan(options, fallback, thickness);
                spec.min_first = a.main_size(x.limits.min);
                spec.min_second = a.main_size(y.limits.min);
                spec.divider_thickness = thickness;
                range.max = [a.main_size(x.limits.max), a.main_size(y.limits.max)];
                let main = index(a);
                let cross = index(a.cross());
                range.requested = x.requested[main]
                    .map(|(id, n)| (id, false, n))
                    .or_else(|| y.requested[main].map(|(id, n)| (id, true, n)));
                let mut requested = [None; 2];
                requested[cross] = x.requested[cross].or(y.requested[cross]);
                let min = a.pack_size(
                    spec.min_first + spec.min_second + thickness,
                    a.cross_size(x.limits.min).max(a.cross_size(y.limits.min)),
                );
                let max = a.pack_size(
                    range.max[0] + range.max[1] + thickness,
                    a.cross_size(x.limits.max)
                        .min(a.cross_size(y.limits.max))
                        .max(a.cross_size(min)),
                );
                Plan {
                    limits: Limits { min, max },
                    requested,
                }
            }
        }
    }
    fn arrange(&self, r: Rect, panes: &mut Vec<(WidgetId, Rect)>, handles: &mut Vec<Handle>) {
        match self {
            Self::Pane(id) => panes.push((*id, r)),
            Self::Split {
                id,
                spec,
                range,
                children,
            } => {
                let resolved = range.resolve(*spec, r);
                if let Ok((left, divider, right)) = solve_split_rects(&resolved, r) {
                    handles.push(Handle {
                        id: *id,
                        axis: spec.axis,
                        resolved,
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
    resolved: SplitSpec,
    id: WidgetId,
    axis: Axis,
    area: Rect,
    rect: Rect,
}
impl Handle {
    fn span(self) -> f32 {
        (self.axis.main_size(self.area.size()) - self.resolved.divider_thickness).max(0.)
    }
    fn position(self) -> f32 {
        self.axis.main_origin(self.rect) - self.axis.main_origin(self.area)
    }
    fn travel(self) -> (f32, f32) {
        let min = self.resolved.min_first;
        let max = self.span() - self.resolved.min_second;
        if min > max {
            (self.position(), self.position())
        } else {
            (min, max)
        }
    }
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
    options: HashMap<WidgetId, Options>,
    unsatisfied: Vec<WidgetId>,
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
            options: HashMap::new(),
            unsatisfied: vec![],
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
    /// Override the shared minimum and optionally cap each axis. Use infinity for
    /// an uncapped axis. Returns false for invalid limits or an unknown pane.
    pub fn set_limits(&mut self, pane: WidgetId, limits: Limits) -> bool {
        let Ok(limits) = Limits::new(limits.min, limits.max) else {
            return false;
        };
        if !self.widgets.contains_key(&pane) {
            return false;
        }
        self.options.entry(pane).or_default().limits = Some(limits);
        true
    }
    /// Request a logical pixel extent, applied at the next layout. Narrowing and
    /// maximizing retain it. Moving the divider updates it. When both sides ask
    /// for the same space, the leading request wins within both sides' limits.
    pub fn size_to(&mut self, pane: WidgetId, axis: Axis, px: f32) -> bool {
        if !self.widgets.contains_key(&pane) || !px.is_finite() || px < 0. {
            return false;
        }
        self.options.entry(pane).or_default().pixels[index(axis)] = Some(px);
        true
    }
    /// Current width or height of a visible pane after layout, in logical pixels.
    #[must_use]
    pub fn extent(&self, pane: WidgetId, axis: Axis) -> Option<f32> {
        self.pane_bounds(pane).map(|r| axis.main_size(r.size()))
    }
    /// Visible panes outside their limits at the last layout. A host can use this
    /// to switch to single-pane navigation. Maximization suspends the limits.
    #[must_use]
    pub fn unsatisfied_limits(&self) -> &[WidgetId] {
        &self.unsatisfied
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
            range: Range {
                max: [f32::INFINITY; 2],
                requested: None,
            },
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
        self.options.remove(&pane);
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
        self.unsatisfied.clear();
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
        let Some(h) = self.handles.iter().copied().find(|v| v.id == h.id) else {
            return;
        };
        let mut resolved = h.resolved;
        let Ok(ratio) = resolved.drag_to(h.area, pos) else {
            return;
        };
        let span = h.span();
        let first = ratio * span;
        if (first - h.position()).abs() < 0.001 {
            return;
        }
        if let Some(Tree::Split { spec, range, .. }) = self.root.find(h.id) {
            spec.ratio = ratio;
            if let Some((id, trailing, _)) = range.requested {
                let px = if trailing { span - first } else { first };
                self.size_to(id, h.axis, px);
            }
            self.layout(self.bounds, c);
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
        if let Some(h) = self.handles.iter().copied().find(|h| h.id == target) {
            let step = c.theme.spacing.s2;
            let delta = match action {
                AccessAction::Focus => {
                    let previous = self.focused.replace(h.id);
                    let mut result = EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                    self.blur(previous, c, &mut result);
                    return result;
                }
                AccessAction::Increment => step,
                AccessAction::Decrement => -step,
                AccessAction::SetValueNumber(v) if v.is_finite() => *v as f32 - h.position(),
                _ => return EventResponse::IGNORED,
            };
            let mut pos = h.rect.center();
            match h.axis {
                Axis::Horizontal => pos.x += delta,
                Axis::Vertical => pos.y += delta,
            }
            self.resize(h, pos, c);
            return EventResponse::HANDLED_REPAINT;
        }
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
        self.unsatisfied.clear();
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
            self.root.plan(&self.options, self.minimum, thickness);
            self.root.arrange(r, &mut self.panes, &mut self.handles);
            // A divider that cannot move only separates.
            self.handles.retain(|h| {
                let (min, max) = h.travel();
                max - min > 0.001
            });
        }
        let ctx = self.context(c);
        let mut root = LayoutNode::new(self.id, "PaneGrid", WidgetRole::Container, r);
        for &(id, bounds) in &self.panes {
            if self.maximized.is_none() {
                let limits = self
                    .options
                    .get(&id)
                    .and_then(|o| o.limits)
                    .unwrap_or(Limits {
                        min: self.minimum,
                        ..Limits::NONE
                    });
                let outside =
                    |v: f32, min: f32, max: f32| v + 0.001 < min.max(thickness) || v > max + 0.001;
                if outside(bounds.width, limits.min.width, limits.max.width)
                    || outside(bounds.height, limits.min.height, limits.max.height)
                {
                    self.unsatisfied.push(id);
                }
            }
            if let Some(w) = self.widgets.get_mut(&id) {
                let node = w.layout(bounds, &ctx);
                if !node.interactive {
                    self.nested.push(id);
                }
                root.children.push(node);
            }
        }
        for h in &self.handles {
            let (min, max) = h.travel();
            root.children.push(
                LayoutNode::new(h.id, "Resize", WidgetRole::Control, h.rect)
                    .with_semantics(
                        Semantics::new(AccessRole::Slider)
                            .named("Resize")
                            .described(if h.axis == Axis::Horizontal {
                                "Width of the pane on the left"
                            } else {
                                "Height of the pane above"
                            })
                            .with_range(
                                h.position() as f64,
                                min as f64,
                                max as f64,
                                c.theme.spacing.s2 as f64,
                            )
                            .with_actions(&[
                                AccessActionKind::Focus,
                                AccessActionKind::Increment,
                                AccessActionKind::Decrement,
                                AccessActionKind::SetValue,
                            ]),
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
