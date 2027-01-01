use super::*;
use crate::input::{CursorIcon, PointerKind, pointer_info};
pub(super) fn region(a: Point, b: Point) -> Rect {
    Rect::new(
        a.x.min(b.x),
        a.y.min(b.y),
        (a.x - b.x).abs(),
        (a.y - b.y).abs(),
    )
}
impl Scene3d {
    fn hit(&self, p: Point) -> Option<Pick3d> {
        self.pick(p, pointer_info().kind == PointerKind::Touch)
            .into_iter()
            .find(|h| h.visible)
    }
    fn key(&mut self, key: Key, m: Modifiers, ctx: &UiContext<'_>) -> bool {
        if m.ctrl || m.meta {
            return false;
        }
        let r = self.rect;
        match key {
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => {
                let (x, y) = match key {
                    Key::ArrowUp => (0., -1.),
                    Key::ArrowDown => (0., 1.),
                    Key::ArrowLeft => (-1., 0.),
                    _ => (1., 0.),
                };
                if m.shift {
                    self.camera
                        .pan(r, Point::new(x * r.width * 0.1, y * r.height * 0.1))
                } else {
                    self.camera
                        .orbit(self.camera.target, -f64::from(x) * 0.2, f64::from(y) * 0.2)
                }
            }
            Key::Home | Key::Character('f') => self.fit(),
            Key::Character(ch @ '1'..='7') => {
                use View3d::*;
                self.transition(
                    [Front, Back, Left, Right, Top, Bottom, Isometric][ch as usize - '1' as usize],
                    ctx.theme,
                );
                return true;
            }
            Key::Character('+' | '=') => self.camera.zoom(r, r.center(), 1.25),
            Key::Character('-') => self.camera.zoom(r, r.center(), 0.8),
            Key::PageUp | Key::PageDown => {
                let current = self.selected.first().copied();
                let next = if key == Key::PageUp {
                    self.objects()
                        .rev()
                        .find(|t| current.is_none_or(|c| *t < c))
                        .or_else(|| self.objects().next_back())
                } else {
                    self.objects()
                        .find(|t| current.is_none_or(|c| *t > c))
                        .or_else(|| self.objects().next())
                };
                self.select(next);
            }
            Key::Escape => {
                self.drag = None;
                self.selected.clear();
                self.hover = None
            }
            _ => return false,
        }
        self.flight = None;
        self.invalidate();
        true
    }
    pub(super) fn input(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let before = self.focused_anchor;
        let mut result = if self.capture.is_none() && self.drag.is_none() {
            self.grip_input(e, c).unwrap_or_else(|| self.route(e, c))
        } else {
            self.route(e, c)
        };
        if before != self.focused_anchor && !matches!(e, Event::FocusLost) {
            let ctx = self.child_context(c);
            if let Some(old) = self
                .anchors
                .iter_mut()
                .find(|a| Some(a.child.id()) == before)
            {
                let r = old.child.handle_event(&Event::FocusLost, &ctx);
                result.needs_repaint |= r.needs_repaint;
                result.request_tick |= r.request_tick;
            }
        }
        result
    }
    fn route(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let child = self.child_context(c);
        let mut result = EventResponse::IGNORED;
        let point = e.pointer_position();
        let broadcast = matches!(e, Event::Tick { .. } | Event::FocusLost);
        let captured = self.capture;
        if matches!(e, Event::PointerUp { .. } | Event::FocusLost) {
            self.capture = None
        }
        if self.drag.is_none() || broadcast {
            for a in self.anchors.iter_mut().rev() {
                let Some(b) = a.rect else { continue };
                if point.is_some_and(|p| {
                    !captured.map_or_else(|| b.contains_half_open(p), |id| id == a.child.id())
                }) {
                    continue;
                }
                let response = a.child.handle_event(e, &child);
                if response.request_focus {
                    self.focused_anchor = Some(a.child.id())
                }
                if response.release_focus {
                    self.focused_anchor = None
                }
                result = result.merge(response);
                if !broadcast && (response.handled || point.is_some()) {
                    if matches!(e, Event::PointerDown { .. }) {
                        self.capture = Some(a.child.id())
                    }
                    return result;
                }
            }
        }
        let r = self.rect;
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if c.is_focused(self.id) {
                let ids: Vec<_> = std::iter::once(self.id)
                    .chain(
                        self.anchors
                            .iter()
                            .filter(|a| a.rect.is_some())
                            .map(|a| a.child.id()),
                    )
                    .chain(
                        self.handles
                            .iter()
                            .filter(|h| h.bounds.is_some())
                            .map(|h| h.id),
                    )
                    .collect();
                let i = ids
                    .iter()
                    .position(|&id| Some(id) == child.focused)
                    .unwrap_or(0);
                let next = if modifiers.shift {
                    i.checked_sub(1)
                } else {
                    Some(i + 1)
                };
                if let Some(&id) = next.and_then(|i| ids.get(i)) {
                    self.focused_anchor = (id != self.id).then_some(id);
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
        }
        let mut focus = false;
        match *e {
            Event::Tick { dt_ms } => {
                let Some(f) = &mut self.flight else {
                    return result;
                };
                f.elapsed += dt_ms.max(0.);
                let t = if c.theme.motion.reduced {
                    1.
                } else {
                    (f.elapsed / c.theme.motion.normal_ms.max(1.)).min(1.)
                };
                self.camera = f.from.between(f.to, (t * t * (3. - 2. * t)).into());
                if t >= 1. {
                    self.flight = None
                }
                self.invalidate()
            }
            Event::FocusLost => {
                self.drag = None;
                self.focused_anchor = None;
                self.hover = None;
                self.invalidate();
                return result;
            }
            Event::PointerDown {
                pos,
                button,
                modifiers,
            } if r.contains_half_open(pos) => {
                self.focused_anchor = None;
                let hit = self.hit(pos);
                self.set_hover(hit.map(|h| h.target));
                self.drag = Some(Drag {
                    start: pos,
                    last: pos,
                    pivot: hit.map_or(self.camera.target, |h| h.point),
                    pan: modifiers.shift || button != MouseButton::Left,
                    region: modifiers.alt,
                    moved: false,
                });
                self.flight = None;
                focus = true;
                self.invalidate()
            }
            Event::PointerMove(pos) => {
                if let Some(d) = &mut self.drag {
                    let dx = pos.x - d.last.x;
                    let dy = pos.y - d.last.y;
                    d.moved |= dx.hypot(dy) > c.theme.spacing.s0_5;
                    if d.moved {
                        if !d.region {
                            if d.pan {
                                self.camera.pan(r, Point::new(dx, dy))
                            } else {
                                let s = std::f64::consts::PI / f64::from(r.height.max(1.));
                                self.camera
                                    .orbit(d.pivot, -f64::from(dx) * s, f64::from(dy) * s)
                            }
                            self.hover = None;
                            self.invalidate();
                        }
                        if let Some(d) = &mut self.drag {
                            d.last = pos
                        }
                    }
                } else {
                    let hover = self.hit(pos).map(|h| h.target);
                    let changed = self.hover != hover;
                    self.set_hover(hover);
                    return EventResponse {
                        cursor: r.contains_half_open(pos).then_some(CursorIcon::Crosshair),
                        needs_repaint: changed,
                        ..result
                    };
                }
            }
            Event::PointerUp { pos, modifiers, .. } => {
                let Some(d) = self.drag.take() else {
                    return result;
                };
                if d.moved && d.region {
                    self.select(self.region(region(d.start, pos), pos.x < d.start.x))
                } else if !d.moved && r.contains_half_open(pos) {
                    // A press that was called off ends outside, and chooses nothing.
                    self.last_pick = self.hit(pos);
                    let target = self.last_pick.map(|h| h.target);
                    if modifiers.shift || modifiers.primary() {
                        if let Some(k) = target {
                            if !self.selected.remove(&k) {
                                self.selected.insert(k);
                            }
                        }
                    } else {
                        self.select(target)
                    }
                }
                self.invalidate()
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if r.contains_half_open(pos) => {
                if modifiers.shift || delta_x != 0. || pointer_info().kind == PointerKind::Touch {
                    self.camera.pan(r, Point::new(-delta_x, -delta_y))
                } else {
                    self.camera
                        .zoom(r, pos, (-f64::from(delta_y) * 0.002).exp())
                }
                self.flight = None;
                self.invalidate()
            }
            Event::Magnify { pos, delta } if r.contains_half_open(pos) => {
                self.camera.zoom(r, pos, 1. + f64::from(delta));
                self.flight = None;
                self.invalidate()
            }
            Event::Rotate { pos, delta } if r.contains_half_open(pos) => {
                self.camera
                    .twist(self.camera.unproject(r, pos, 0.), delta.into());
                self.flight = None;
                self.invalidate()
            }
            Event::KeyDown { key, modifiers, .. }
                if child.is_focused(self.id) && self.key(key, modifiers, c) => {}
            _ => return result,
        }
        result.merge(EventResponse {
            request_focus: focus,
            request_tick: self.flight.is_some(),
            cursor: self.drag.as_ref().map(|_| CursorIcon::Grabbing),
            ..EventResponse::HANDLED_REPAINT
        })
    }
}
