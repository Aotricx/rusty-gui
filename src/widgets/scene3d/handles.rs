//! Screen-sized manipulation controls. Applications own the edit transaction.
use super::*;
use std::f64::consts::TAU;

/// A world-axis translation or right-handed rotation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handle3d {
    /// Slide along the supplied unit direction.
    Move,
    /// Turn about the axis through the supplied origin.
    Turn,
}
/// Lifetime of an edit from a handle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HandlePhase3d {
    /// Apply a temporary preview relative to the original model.
    Changing,
    /// Commit the total change.
    Finished,
    /// Discard the preview and restore the original model.
    Cancelled,
}
/// A total change since pointer down or the first arrow key. Never incremental.
#[derive(Clone, Copy, Debug)]
pub struct HandleEvent3d {
    /// The widget ID returned by the scene.
    pub id: WidgetId,
    /// Preview, commit or rollback.
    pub phase: HandlePhase3d,
    /// World displacement, zero for turns or cancellation.
    pub delta: V,
    /// Right-handed radians, zero for translations or cancellation.
    pub angle: f64,
}
pub(super) struct Control {
    pub id: WidgetId,
    label: String,
    point: V,
    axis: V,
    kind: Handle3d,
    step: f64,
    center: Point,
    dir: Point,
    pub bounds: Option<Rect>,
}
#[derive(Clone, Copy)]
pub(super) struct Edit {
    pub id: WidgetId,
    start: Option<Point>,
    last: Point,
    amount: f64,
    scale: f64,
    dir: Point,
    center: Point,
}
impl Scene3d {
    /// Mount a fixed-size grip. Arrow keys use the positive step in world
    /// units or radians. The returned ID also identifies change events.
    pub fn handle(
        &mut self,
        label: impl AsRef<str>,
        point: V,
        axis: V,
        kind: Handle3d,
        step: f64,
    ) -> Result<WidgetId, SceneError> {
        if !valid(point) || !valid(axis) || unit(axis) == [0.; 3] || !step.is_finite() || step <= 0.
        {
            return Err(SceneError::Coordinate);
        }
        let id = WidgetId::next();
        self.handles.push(Control {
            id,
            label: display_text(label.as_ref()).into_owned(),
            point,
            axis: unit(axis),
            kind,
            step,
            center: Point::ZERO,
            dir: Point::ZERO,
            bounds: None,
        });
        Ok(id)
    }
    /// Reposition a grip after accepting the final edit.
    pub fn move_handle(&mut self, id: WidgetId, point: V) -> bool {
        if !valid(point) {
            return false;
        }
        let Some(h) = self.handles.iter_mut().find(|h| h.id == id) else {
            return false;
        };
        h.point = point;
        true
    }
    /// Remove a grip, cancelling any unfinished edit first.
    pub fn remove_handle(&mut self, id: WidgetId) -> bool {
        if self.edit.is_some_and(|e| e.id == id) {
            self.end_edit(HandlePhase3d::Cancelled);
        }
        if self.focused_anchor == Some(id) {
            self.focused_anchor = None;
        }
        let n = self.handles.len();
        self.handles.retain(|h| h.id != id);
        n != self.handles.len()
    }
    /// Current hit rectangle, absent for hidden grips.
    pub fn handle_bounds(&self, id: WidgetId) -> Option<Rect> {
        self.handles.iter().find(|h| h.id == id)?.bounds
    }
    /// Drain in order after input. Consecutive previews of the same edit
    /// coalesce. Each completion or cancellation is retained. Apply events to
    /// the starting value. Escape and lost focus return a zero change.
    pub fn take_handle_event(&mut self) -> Option<HandleEvent3d> {
        self.handle_events.pop_front()
    }
    pub(super) fn layout_handles(&mut self, ctx: &UiContext<'_>, node: &mut LayoutNode) {
        let size = ctx.control_height().max(if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.xs
        });
        let radius = size + ctx.theme.spacing.s4;
        let paired = self.handles.iter().any(|h| h.kind == Handle3d::Turn);
        let [x, y, _] = self.camera.axes;
        for i in 0..self.handles.len() {
            let projection = self.project(self.handles[i].point);
            let h = &mut self.handles[i];
            let delta = Point::new(dot(x, h.axis) as f32, -dot(y, h.axis) as f32);
            let len = delta.x.hypot(delta.y);
            h.dir = if h.kind == Handle3d::Turn || len < 1e-4 {
                Point::new(0., -1.)
            } else {
                Point::new(delta.x / len, delta.y / len)
            };
            h.center = projection.screen;
            let edit = self.edit.filter(|e| e.id == h.id);
            let amount = edit.map_or(0., |e| e.amount);
            let mut d = h.dir;
            if let Some(e) = edit {
                if h.kind == Handle3d::Turn {
                    let (s, c) = (amount / e.scale).sin_cos();
                    d = Point::new(s as f32, -c as f32);
                } else {
                    let v = (amount / e.scale) as f32;
                    h.center = Point::new(e.center.x + v * e.dir.x, e.center.y + v * e.dir.y);
                }
            }
            let reach = if paired && h.kind == Handle3d::Move {
                radius + size + ctx.theme.spacing.touch_gap
            } else {
                radius
            };
            let pos = Point::new(h.center.x + d.x * reach, h.center.y + d.y * reach);
            let b = Rect::new(pos.x - size * 0.5, pos.y - size * 0.5, size, size);
            let visible = projection.visible && self.rect.contains_half_open(pos);
            h.bounds = (visible || edit.is_some()).then_some(b);
            if h.bounds.is_none() {
                if self.focused_anchor == Some(h.id) {
                    self.focused_anchor = None
                }
                continue;
            }
            let semantics = Semantics::new(AccessRole::Button)
                .with_role_description("3D handle")
                .named(&h.label)
                .with_text_value(format!("{amount:.4}"))
                .described("Arrows preview, Enter applies, Escape cancels.")
                .with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::Press,
                    AccessActionKind::Increment,
                    AccessActionKind::Decrement,
                ]);
            node.children.push(
                LayoutNode::new(h.id, &h.label, WidgetRole::Control, b)
                    .with_interactive(true)
                    .with_semantics(semantics),
            );
        }
    }
    pub(super) fn paint_handles(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        for h in &self.handles {
            let Some(b) = h.bounds else { continue };
            let p = b.center();
            let active = self.edit.is_some_and(|e| e.id == h.id);
            let ink = if active {
                t.palette.accent
            } else {
                t.palette.text
            };
            let r = b.width * 0.32;
            let w = t.spacing.s0_5;
            for (stroke, color) in [(w * 2., t.palette.surface), (w, ink)] {
                if h.kind == Handle3d::Turn {
                    let mut a = p;
                    for i in 1..=64 {
                        let (s, k) = (TAU * f64::from(i) / 64.).sin_cos();
                        let dx = p.x - h.center.x;
                        let dy = p.y - h.center.y;
                        let q = Point::new(
                            h.center.x + dx * k as f32 - dy * s as f32,
                            h.center.y + dx * s as f32 + dy * k as f32,
                        );
                        c.draw_line(a, q, stroke, color);
                        a = q;
                    }
                } else {
                    c.draw_line(h.center, p, stroke, color);
                }
            }
            c.fill_circle(p, r + w, t.palette.surface);
            c.fill_circle(p, r, ink);
            let fg = if active {
                t.palette.accent_ink
            } else {
                t.palette.surface
            };
            let d = if h.kind == Handle3d::Turn {
                Point::new(1., 0.)
            } else {
                h.dir
            };
            for side in [-1., 1.] {
                let tip = Point::new(p.x + r * 0.45 * d.x, p.y + r * 0.45 * d.y);
                c.draw_line(
                    tip,
                    Point::new(
                        p.x - r * 0.35 * d.x - side * r * 0.45 * d.y,
                        p.y - r * 0.35 * d.y + side * r * 0.45 * d.x,
                    ),
                    w,
                    fg,
                );
            }
            if ctx.is_focus_visible(self.id) && self.focused_anchor == Some(h.id) {
                c.draw_focus_ring(
                    b,
                    CornerRadii::all(t.radii.sm),
                    t.focus_width,
                    t.focus_offset,
                    t.palette.focus,
                );
            }
        }
    }
    fn begin_edit(&mut self, id: WidgetId, start: Option<Point>) {
        let Some(h) = self.handles.iter().find(|h| h.id == id) else {
            return;
        };
        let [x, y, z] = self.camera.axes;
        let projection = dot(x, h.axis).hypot(dot(y, h.axis));
        let scale = if h.kind == Handle3d::Turn {
            if dot(z, h.axis) < 0. { 1. } else { -1. }
        } else {
            self.camera.height
                / f64::from(self.rect.height)
                / if projection < 1e-4 { 1. } else { projection }
        };
        self.edit = Some(Edit {
            id,
            start,
            last: start.unwrap_or(Point::ZERO),
            amount: 0.,
            dir: h.dir,
            center: h.center,
            scale,
        });
        self.focused_anchor = Some(id);
        self.flight = None;
        self.drag = None;
        self.set_hover(None);
    }
    fn update(&mut self, p: Point) {
        let Some(e) = &mut self.edit else { return };
        let Some(start) = e.start else { return };
        let Some(h) = self.handles.iter().find(|h| h.id == e.id) else {
            return;
        };
        if h.kind == Handle3d::Move {
            e.amount = f64::from((p.x - start.x) * e.dir.x + (p.y - start.y) * e.dir.y) * e.scale;
        } else {
            let (x, y) = (
                f64::from(e.last.x - e.center.x),
                f64::from(e.last.y - e.center.y),
            );
            let (u, v) = (f64::from(p.x - e.center.x), f64::from(p.y - e.center.y));
            if u == 0. && v == 0. {
                return;
            }
            e.amount += (x * v - y * u).atan2(x * u + y * v) * e.scale;
        }
        e.last = p;
    }
    fn end_edit(&mut self, phase: HandlePhase3d) {
        let Some(e) = self.edit else { return };
        let Some(h) = self.handles.iter().find(|h| h.id == e.id) else {
            return;
        };
        let value = if phase == HandlePhase3d::Cancelled {
            0.
        } else {
            e.amount
        };
        if self
            .handle_events
            .back()
            .is_some_and(|last| last.id == e.id && last.phase == HandlePhase3d::Changing)
        {
            self.handle_events.pop_back();
        }
        self.handle_events.push_back(HandleEvent3d {
            id: e.id,
            phase,
            delta: if h.kind == Handle3d::Move {
                mul(h.axis, value)
            } else {
                [0.; 3]
            },
            angle: if h.kind == Handle3d::Turn { value } else { 0. },
        });
        if phase != HandlePhase3d::Changing {
            self.edit = None;
        }
    }
    fn step_handle(&mut self, id: WidgetId, sign: f64, phase: HandlePhase3d) {
        if self.edit.is_none() {
            self.begin_edit(id, None);
        }
        if let Some(e) = &mut self.edit {
            if let Some(h) = self.handles.iter().find(|h| h.id == id) {
                let next = e.amount + sign * h.step;
                if next.is_finite() {
                    e.amount = next;
                }
            }
        }
        self.end_edit(phase);
    }
    pub(super) fn grip_access(&mut self, id: WidgetId, a: &AccessAction) -> Option<EventResponse> {
        self.handle_bounds(id)?;
        if self.edit.is_some_and(|e| e.id != id) {
            self.end_edit(HandlePhase3d::Cancelled);
        }
        self.focused_anchor = Some(id);
        match a {
            AccessAction::Focus => {}
            AccessAction::Press | AccessAction::Increment => {
                self.step_handle(id, 1., HandlePhase3d::Finished)
            }
            AccessAction::Decrement => self.step_handle(id, -1., HandlePhase3d::Finished),
            _ => return None,
        }
        Some(EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        })
    }
    pub(super) fn grip_input(
        &mut self,
        event: &Event,
        ctx: &UiContext<'_>,
    ) -> Option<EventResponse> {
        use HandlePhase3d::*;
        let focused = self
            .focused_anchor
            .filter(|&id| self.handle_bounds(id).is_some() && ctx.is_focused(self.id));
        match *event {
            Event::FocusLost => {
                self.end_edit(Cancelled);
                return None;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.rect.contains_half_open(pos) => {
                if self.edit.is_some() {
                    self.end_edit(Cancelled);
                }
                let h = self
                    .handles
                    .iter()
                    .rev()
                    .find(|h| h.bounds.is_some_and(|r| r.contains_half_open(pos)))?;
                self.begin_edit(h.id, Some(pos));
            }
            Event::PointerMove(p) if self.edit.is_some_and(|e| e.start.is_some()) => {
                self.update(p);
                self.end_edit(Changing);
            }
            Event::PointerUp { pos, .. } if self.edit.is_some_and(|e| e.start.is_some()) => {
                self.update(pos);
                self.end_edit(Finished);
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } if self.edit.is_some() => self.end_edit(Cancelled),
            Event::KeyDown {
                key: Key::Enter, ..
            } if self.edit.is_some() => self.end_edit(Finished),
            Event::KeyDown { key: Key::Tab, .. } => {
                self.end_edit(Cancelled);
                return None;
            }
            Event::KeyDown { key, modifiers, .. }
                if !modifiers.primary() && self.edit.is_none_or(|e| e.start.is_none()) =>
            {
                let sign = match key {
                    Key::ArrowLeft | Key::ArrowDown => -1.,
                    Key::ArrowRight | Key::ArrowUp => 1.,
                    _ => return None,
                };
                self.step_handle(focused?, sign, Changing);
            }
            Event::Magnify { .. } | Event::Rotate { .. } | Event::Scroll { .. }
                if self.edit.is_some() =>
            {
                return Some(EventResponse::HANDLED_REPAINT);
            }
            _ => return None,
        }
        Some(EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        })
    }
}
