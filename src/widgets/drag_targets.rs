//! In-app moves across unrelated views. The host owns the data and validates each destination.
use super::{card::navigate, label};
use crate::{
    AccessAction, AccessRole, Canvas, CornerRadii, Event, EventResponse, FontWeight, Key,
    LayoutNode, MouseButton, Point, Rect, Semantics, TouchPhase, UiContext, WidgetId, WidgetRole,
    font, input::finger_slop,
};
use std::{collections::HashMap, hash::Hash};

/// A visible destination. Keys must be unique across the current view.
pub struct DragTarget<K> {
    key: K,
    name: String,
    bounds: Rect,
    enabled: bool,
    folder: bool,
    id: WidgetId,
}
impl<K> DragTarget<K> {
    /// A breadcrumb, row or other destination in window coordinates.
    pub fn new(key: K, name: impl Into<String>, bounds: Rect) -> Self {
        Self {
            key,
            name: name.into(),
            bounds,
            enabled: true,
            folder: false,
            id: WidgetId::next(),
        }
    }
    /// The destination, as the application named it.
    pub fn key(&self) -> &K {
        &self.key
    }
    /// Request navigation when a drag rests here.
    #[must_use]
    pub fn folder(mut self) -> Self {
        self.folder = true;
        self
    }
    /// Keep this destination visible but refuse moves and navigation.
    #[must_use]
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

struct Press {
    finger: Option<u64>,
    origin: Point,
    at: Point,
    dragging: bool,
}

/// A move shared by the source and all destination views. Register visible targets
/// on every layout, including an empty frame during a refresh. Route events here
/// first while active and call [cancel](Self::cancel) on loss of capture.
/// The source keys outlive the rows. No method changes the application's data.
pub struct DragTargets<K> {
    targets: Vec<DragTarget<K>>,
    keys: Vec<K>,
    press: Option<Press>,
    current: Option<usize>,
    dwell: f32,
    elapsed: f32,
    opened: bool,
    open: Option<K>,
    proposal: Option<(Vec<K>, K)>,
}
impl<K> Default for DragTargets<K> {
    fn default() -> Self {
        Self {
            targets: vec![],
            keys: vec![],
            press: None,
            current: None,
            dwell: 600.,
            elapsed: 0.,
            opened: false,
            open: None,
            proposal: None,
        }
    }
}
impl<K: Clone + Eq + Hash> DragTargets<K> {
    /// Idle controller with a 600 ms folder delay.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Time to hover before opening a folder, in milliseconds.
    #[must_use]
    pub fn with_dwell_ms(mut self, ms: f32) -> Self {
        self.dwell = ms.max(0.);
        self
    }
    /// Replace the entire hit map, retaining dwell and assistive identity by key.
    pub fn set_targets(&mut self, targets: impl IntoIterator<Item = DragTarget<K>>) {
        let old = self.highlight().cloned();
        let ids: HashMap<_, _> = self
            .targets
            .drain(..)
            .map(|t| (t.key, (t.id, t.folder)))
            .collect();
        self.targets.extend(
            targets
                .into_iter()
                .filter(|t| !t.bounds.is_empty())
                .map(|mut t| {
                    if let Some((id, _)) = ids.get(&t.key) {
                        t.id = *id;
                    }
                    t
                }),
        );
        // A refreshed view must never choose a new keyboard destination on its own.
        self.current = old
            .as_ref()
            .and_then(|k| self.targets.iter().position(|t| t.enabled && t.key == *k));
        if self
            .current
            .is_none_or(|i| ids[&self.targets[i].key].1 != self.targets[i].folder)
        {
            self.reset_clock();
        }
        if let Some(p) = &self.press {
            if p.dragging {
                self.point(p.at);
            }
        }
    }
    /// Capture a left press or raw touch on a drag handle. A tap alone never drops.
    pub fn begin(&mut self, keys: impl IntoIterator<Item = K>, event: &Event) -> EventResponse {
        let (origin, finger) = match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => (pos, None),
            Event::Touch {
                id,
                pos,
                phase: TouchPhase::Started,
            } => (pos, Some(id)),
            _ => return EventResponse::IGNORED,
        };
        if self.active() {
            return EventResponse::IGNORED;
        }
        self.keys.extend(keys);
        if !self.active() {
            return EventResponse::IGNORED;
        }
        self.press = Some(Press {
            finger,
            origin,
            at: origin,
            dragging: false,
        });
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    /// Start a keyboard move. Arrows choose a destination and Enter proposes the move.
    pub fn command(&mut self, keys: impl IntoIterator<Item = K>) {
        self.cancel();
        self.keys.extend(keys);
        if self.active() {
            self.current = self.targets.iter().position(|t| t.enabled);
        }
    }
    /// Whether a press or move command owns the interaction.
    #[must_use]
    pub fn active(&self) -> bool {
        !self.keys.is_empty()
    }
    /// Pointer anchor and count once the movement threshold has been crossed.
    #[must_use]
    pub fn preview(&self) -> Option<(Point, usize)> {
        self.press
            .as_ref()
            .filter(|p| p.dragging)
            .map(|p| (p.at, self.keys.len()))
    }
    /// Sole eligible destination under the pointer or keyboard cursor.
    #[must_use]
    pub fn highlight(&self) -> Option<&K> {
        self.current.map(|i| &self.targets[i].key)
    }
    /// Consume a request to navigate without ending the drag.
    pub fn take_open(&mut self) -> Option<K> {
        self.open.take()
    }
    /// Consume one proposed move as (sources, destination).
    pub fn take_move(&mut self) -> Option<(Vec<K>, K)> {
        self.proposal.take()
    }
    /// Whether a folder is waiting for more elapsed time.
    #[must_use]
    pub fn wants_tick(&self) -> bool {
        self.preview().is_some()
            && !self.opened
            && self.current.is_some_and(|i| self.targets[i].folder)
    }
    fn reset_clock(&mut self) {
        self.elapsed = 0.;
        self.opened = false;
        self.open = None;
    }
    /// Release the current interaction without proposing a move.
    pub fn cancel(&mut self) {
        self.press = None;
        self.keys.clear();
        self.current = None;
        self.reset_clock();
    }
    fn point(&mut self, pos: Point) {
        // The topmost zone also shields destinations underneath when disabled.
        let hit = self
            .targets
            .iter()
            .rposition(|t| t.bounds.contains_half_open(pos))
            .filter(|&i| self.targets[i].enabled);
        if self.current != hit {
            self.reset_clock();
            self.current = hit;
        }
    }
    fn finish(&mut self) {
        if let Some(key) = self.highlight().cloned() {
            self.proposal = Some((std::mem::take(&mut self.keys), key));
        }
        self.cancel();
    }
    fn travel(&mut self, finger: Option<u64>, pos: Point, end: bool) -> bool {
        let Some(p) = self.press.as_mut().filter(|p| p.finger == finger) else {
            return false;
        };
        p.at = pos;
        p.dragging |=
            (p.origin.x - pos.x).hypot(p.origin.y - pos.y) >= finger_slop(finger.is_some());
        if p.dragging {
            self.point(pos);
        }
        if end {
            self.finish();
        }
        true
    }
    /// Route events from the common ancestor. Unrelated contacts pass through.
    pub fn event(&mut self, event: &Event) -> EventResponse {
        if !self.active() {
            return EventResponse::IGNORED;
        }
        let handled = match *event {
            Event::KeyDown {
                key: Key::Escape, ..
            }
            | Event::FocusLost => {
                self.cancel();
                true
            }
            Event::KeyDown { key: Key::Tab, .. } => {
                self.cancel();
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerMove(pos) => self.travel(None, pos, false),
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => self.travel(None, pos, true),
            Event::Touch { id, pos, phase } => match phase {
                TouchPhase::Moved | TouchPhase::Ended => {
                    self.travel(Some(id), pos, phase == TouchPhase::Ended)
                }
                TouchPhase::Cancelled
                    if self.press.as_ref().is_some_and(|p| p.finger == Some(id)) =>
                {
                    self.cancel();
                    true
                }
                _ => false,
            },
            Event::Tick { dt_ms } if self.wants_tick() => {
                self.elapsed += dt_ms.max(0.);
                if self.elapsed >= self.dwell {
                    self.opened = true;
                    self.open = self.highlight().cloned();
                }
                return EventResponse {
                    needs_repaint: self.opened,
                    request_tick: self.wants_tick(),
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, .. } if self.press.is_none() => match key {
                Key::Enter | Key::Character(' ') => {
                    if self.current.is_some() {
                        self.finish();
                    }
                    true
                }
                Key::Home
                | Key::End
                | Key::ArrowUp
                | Key::ArrowDown
                | Key::ArrowLeft
                | Key::ArrowRight => {
                    self.current = navigate(self.current, self.targets.len(), key, |i| {
                        self.targets[i].enabled
                    });
                    true
                }
                _ => false,
            },
            _ => false,
        };
        EventResponse {
            handled,
            needs_repaint: handled,
            request_tick: self.wants_tick(),
            ..EventResponse::IGNORED
        }
    }
    /// Accessible commands for a move. Use in place of the normal rows during the command.
    pub fn nodes(&self, ctx: &UiContext<'_>) -> Vec<LayoutNode> {
        let p = &ctx.theme.palette;
        self.targets
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let enabled = self.active() && t.enabled;
                LayoutNode::new(t.id, &t.name, WidgetRole::Control, t.bounds)
                    .with_interactive(enabled)
                    .with_contrast(if enabled { p.text } else { p.muted }, p.surface, false)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(format!("Move to {}", t.name))
                            .disabled(!enabled)
                            .selected(self.current == Some(i)),
                    )
            })
            .collect()
    }
    /// Focus or press a current move destination by its accessibility id.
    pub fn action(&mut self, id: WidgetId, action: &AccessAction) -> EventResponse {
        let Some(i) = self
            .targets
            .iter()
            .position(|t| t.id == id && t.enabled && self.active())
        else {
            return EventResponse::IGNORED;
        };
        match action {
            AccessAction::Focus => {
                self.press = None;
                self.reset_clock();
                self.current = Some(i);
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            AccessAction::Press => {
                self.current = Some(i);
                self.finish();
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
    /// Paint after the views, above the highlighted row. The count stays inside the viewport.
    pub fn paint(&self, c: &mut Canvas<'_>, view: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        if let Some(i) = self.current {
            if self.press.is_none() && ctx.focus_visible {
                c.mark_focus(self.targets[i].bounds);
            }
            c.stroke_rounded_rect(
                self.targets[i].bounds,
                CornerRadii::all(t.radii.md),
                t.focus_width,
                p.accent_ink,
            );
        }
        if let Some((at, n)) = self.preview() {
            let text = if n == 1 {
                "1 item".into()
            } else {
                format!("{n} items")
            };
            let size = t.type_scale.label;
            let w = (font::measure_text(&text, size, FontWeight::Medium).width + 2. * s.s3)
                .min(view.width);
            let h = t.control_heights.xs.min(view.height);
            let x = (at.x + s.s3).min(view.right() - w).max(view.x);
            // Leave a small gap above the target outline when there is room.
            let above = at.y - h - s.s3;
            let y = if above >= view.y {
                self.current
                    .map(|i| self.targets[i].bounds.y - h - s.s1)
                    .filter(|&top| top >= view.y)
                    .map_or(above, |top| top.min(above))
            } else {
                at.y + s.s3
            };
            let r = Rect::new(x, y.min(view.bottom() - h).max(view.y), w, h);
            let radius = CornerRadii::all(t.radii.pill);
            c.fill_rounded_rect(r, radius, p.surface_overlay);
            c.stroke_rounded_rect(r, radius, t.border_width(), p.field_edge);
            label(c, r, &text, size, p.text, true);
        }
    }
}
