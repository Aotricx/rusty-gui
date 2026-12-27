//! Independent availability strips for people invited to an event.
use super::label;
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, Insets, Key,
    LayoutNode, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    data_color, locale,
};
use std::{collections::HashMap, ops::Range};

/// Why a participant has no confirmed busy intervals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusyStatus {
    /// No information was supplied.
    Unknown,
    /// The host has requested availability.
    Pending,
    /// The lookup did not succeed.
    Failed,
    /// The host confirms the whole window is free.
    Free,
}
/// One participant. Keys should be unique and stable across refreshes.
pub struct BusyRow {
    key: String,
    name: String,
    status: BusyStatus,
    intervals: Vec<Range<u16>>,
    id: WidgetId,
}
impl BusyRow {
    /// Create an unknown participant.
    #[must_use]
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            key: key.into(),
            name: if name.trim().is_empty() {
                "Guest".into()
            } else {
                crate::untrusted::display_text(&name).into_owned()
            },
            status: BusyStatus::Unknown,
            intervals: vec![],
            id: WidgetId::next(),
        }
    }
    /// Set an explicit status, clearing any previous intervals.
    #[must_use]
    pub fn with_status(mut self, status: BusyStatus) -> Self {
        self.status = status;
        self.intervals.clear();
        self
    }
    /// Supply a complete answer in minutes since local midnight. An empty
    /// answer means free. Malformed intervals leave uncovered time unknown.
    #[must_use]
    pub fn with_busy(mut self, intervals: impl IntoIterator<Item = (u16, u16)>) -> Self {
        self.status = BusyStatus::Free;
        self.intervals.clear();
        for (a, b) in intervals {
            if a >= b || b > 1440 {
                self.status = BusyStatus::Unknown;
                continue;
            }
            self.intervals.push(a..b);
        }
        self.intervals.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<u16>> = vec![];
        for r in self.intervals {
            if let Some(last) = merged.last_mut().filter(|last| last.end >= r.start) {
                last.end = last.end.max(r.end)
            } else {
                merged.push(r)
            }
        }
        self.intervals = merged;
        self
    }
    fn status(&self) -> &'static str {
        match self.status {
            BusyStatus::Unknown if !self.intervals.is_empty() => "Partial",
            BusyStatus::Free if !self.intervals.is_empty() => "Busy",
            BusyStatus::Failed => "Failed",
            BusyStatus::Pending => "Pending",
            BusyStatus::Unknown => "Unknown",
            BusyStatus::Free => "Free",
        }
    }
    fn description(&self) -> String {
        let status = if self.status == BusyStatus::Unknown && !self.intervals.is_empty() {
            "Unknown gaps, busy"
        } else {
            self.status()
        };
        let mut name = format!("{}, {status}", self.name);
        let f = locale::current();
        for span in &self.intervals {
            name.push_str(", ");
            name.push_str(&f.time_range(span.start, span.end));
        }
        name
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Person(usize),
    Page(bool),
}
struct RowBox {
    part: Target,
    rect: Rect,
    strip: Rect,
    id: WidgetId,
}

/// Availability for a proposed interval. Takes its natural height in a
/// scrolling editor. If constrained, pages the rows without a nested scroller.
pub struct BusyRows {
    id: WidgetId,
    window: Range<u16>,
    rows: Vec<BusyRow>,
    items: Vec<RowBox>,
    bounds: Rect,
    active: usize,
    interval: usize,
    hover: Option<(Target, usize)>,
    pressed: Option<Target>,
    person: Option<String>,
    page_size: usize,
    buttons: [WidgetId; 2],
    narrow: bool,
}
impl BusyRows {
    /// Show minutes in the half-open range within one day. Invalid windows
    /// show no availability.
    #[must_use]
    pub fn new(window: Range<u16>) -> Self {
        Self {
            id: WidgetId::next(),
            window,
            rows: vec![],
            items: vec![],
            bounds: Rect::ZERO,
            active: 0,
            interval: 0,
            hover: None,
            pressed: None,
            person: None,
            page_size: 1,
            buttons: [WidgetId::next(), WidgetId::next()],
            narrow: false,
        }
    }
    /// Replace participants in caller order. Keep the focused person by key.
    pub fn set_rows(&mut self, mut rows: Vec<BusyRow>) {
        let focused = self.focused_person();
        let mut ids: HashMap<_, _> = self
            .rows
            .iter()
            .map(|row| (row.key.as_str(), row.id))
            .collect();
        let mut active = 0;
        for (i, row) in rows.iter_mut().enumerate() {
            if Some(row.key.as_str()) == focused {
                active = i
            }
            if let Some(id) = ids.remove(row.key.as_str()) {
                row.id = id
            }
            row.intervals.retain_mut(|span| {
                span.start = span.start.max(self.window.start);
                span.end = span.end.min(self.window.end);
                span.start < span.end
            });
        }
        self.rows = rows;
        self.active = active;
        self.interval = 0;
        self.items.clear();
        self.hover = None;
        self.pressed = None;
    }
    /// Key of the current row for an external details panel.
    pub fn focused_person(&self) -> Option<&str> {
        self.rows.get(self.active).map(|r| r.key.as_str())
    }
    /// Busy interval under the pointer or selected by the keyboard.
    pub fn active_interval(&self) -> Option<Range<u16>> {
        let (i, j) = if let Some((Target::Person(i), j)) = self.hover {
            (i, j)
        } else {
            (self.active, self.interval)
        };
        self.rows.get(i)?.intervals.get(j).cloned()
    }
    /// Consume the person activated by click, tap, Enter or assistive technology.
    pub fn take_person(&mut self) -> Option<String> {
        self.person.take()
    }
    fn metrics(width: f32, ctx: &UiContext<'_>) -> (bool, f32, f32) {
        let t = ctx.theme;
        let s = t.spacing;
        let narrow = width < s.s8 * 15.;
        let text = crate::font::line_height(t.type_scale.copy);
        let height = if narrow {
            text + s.s6 + s.s2
        } else {
            text + s.s3
        };
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        (narrow, height.max(ctx.control_height()), gap)
    }
    fn hit(&self, pos: Point) -> Option<(Target, usize)> {
        let b = self.items.iter().find(|b| b.rect.contains_half_open(pos))?;
        let mut index = 0;
        if let Target::Person(i) = b.part {
            let u = ((pos.x - b.strip.x) / b.strip.width).clamp(0., 1.);
            let minute = self.window.start as f32 + u * self.window.len() as f32;
            index = self.rows[i]
                .intervals
                .iter()
                .enumerate()
                .min_by_key(|(_, r)| {
                    let m = minute as u16;
                    m.abs_diff(m.clamp(r.start, r.end - 1))
                })
                .map_or(0, |(j, _)| j);
        }
        Some((b.part, index))
    }
    fn choose(&mut self, part: Target, index: usize, open: bool) {
        self.hover = None;
        self.interval = index;
        self.active = match part {
            Target::Person(i) => i,
            Target::Page(false) => self.active.saturating_sub(self.page_size),
            Target::Page(true) => {
                (self.active + self.page_size).min(self.rows.len().saturating_sub(1))
            }
        };
        if open && matches!(part, Target::Person(_)) {
            self.person = self.focused_person().map(String::from)
        }
    }
    fn keyboard(&mut self, key: Key) -> bool {
        let Some(row) = self.rows.get(self.active) else {
            return false;
        };
        self.hover = None;
        let last = self.rows.len() - 1;
        let next = match key {
            Key::ArrowUp => self.active.saturating_sub(1),
            Key::ArrowDown => (self.active + 1).min(last),
            Key::PageUp => self.active.saturating_sub(self.page_size),
            Key::PageDown => (self.active + self.page_size).min(last),
            Key::Home => 0,
            Key::End => last,
            Key::ArrowLeft => {
                self.interval = self.interval.saturating_sub(1);
                return true;
            }
            Key::ArrowRight => {
                self.interval = (self.interval + 1).min(row.intervals.len().saturating_sub(1));
                return true;
            }
            Key::Enter | Key::Character(' ') => {
                self.person = Some(row.key.clone());
                return true;
            }
            _ => return false,
        };
        self.active = next;
        self.interval = 0;
        true
    }
    fn valid(&self) -> bool {
        !self.window.is_empty() && self.window.end <= 1440
    }
}
impl Widget for BusyRows {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (_, h, gap) = Self::metrics(c.max_width, ctx);
        c.constrain(Size::new(
            c.max_width.min(ctx.theme.spacing.s8 * 24.),
            (h + gap) * self.rows.len().max(1) as f32 - gap,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.items.clear();
        let t = ctx.theme;
        let s = t.spacing;
        let (narrow, h, gap) = Self::metrics(r.width, ctx);
        self.narrow = narrow;
        let mut root = LayoutNode::new(self.id, "Guest availability", WidgetRole::Container, r);
        if !self.valid() || self.rows.is_empty() {
            return root;
        }
        let stride = h + gap;
        let count = ((r.height + gap) / stride).floor() as usize;
        if count == 0 {
            return root;
        }
        let pages = count < self.rows.len() && count > 1;
        self.page_size = count - usize::from(pages);
        let start = self.active / self.page_size * self.page_size;
        let end = (start + self.page_size).min(self.rows.len());
        let view = crate::overlay::visible_area().unwrap_or(r);
        let first = start + ((view.y - r.y) / stride).floor().max(0.) as usize;
        let last = start + ((view.bottom() - r.y) / stride).ceil().max(0.) as usize;
        let mut add = |b: RowBox, name: String, sem: Semantics| {
            root.children.push(
                LayoutNode::new(b.id, &name, WidgetRole::Control, b.rect)
                    .with_semantics(sem.named(name))
                    .with_contrast(t.palette.text, t.palette.surface, false),
            );
            self.items.push(b)
        };
        let seen = first..last.min(end);
        // The active row is there even out of sight. Otherwise Tab would pass the widget by.
        for i in (start..end).filter(|i| seen.contains(i) || *i == self.active) {
            let row = &self.rows[i];
            let rect = Rect::new(r.x, r.y + stride * (i - start) as f32, r.width, h);
            let strip_h = s.s2 + t.border_width();
            let pad = s.s2;
            let left = if narrow {
                rect.x + pad
            } else {
                rect.x + s.s8 * 4. + pad
            };
            let y = if narrow {
                rect.bottom() - strip_h - pad
            } else {
                rect.center().y - strip_h / 2.
            };
            let right = if narrow {
                rect.right() - pad
            } else {
                rect.right() - s.s8 * 4. - pad
            };
            let strip = Rect::new(left, y, right - left, strip_h);
            let mut sem = Semantics::new(AccessRole::Button)
                .selected(i == self.active)
                .with_place(i + 1, self.rows.len());
            let chosen = row.intervals.get(self.interval);
            if let Some(span) = chosen.filter(|_| i == self.active) {
                // Left and Right go from one time to the next.
                sem = sem.with_text_value(locale::current().time_range(span.start, span.end));
            }
            add(
                RowBox {
                    part: Target::Person(i),
                    rect,
                    strip,
                    id: row.id,
                },
                row.description(),
                sem,
            )
        }
        if pages {
            let w = (r.width - gap) / 2.;
            for (i, (show, name)) in [
                (start > 0, "Previous guests"),
                (end < self.rows.len(), "Next guests"),
            ]
            .into_iter()
            .enumerate()
            {
                if show {
                    let rect = Rect::new(
                        r.x + i as f32 * (w + gap),
                        r.y + self.page_size as f32 * stride,
                        w,
                        h,
                    );
                    add(
                        RowBox {
                            part: Target::Page(i > 0),
                            rect,
                            strip: Rect::ZERO,
                            id: self.buttons[i],
                        },
                        name.into(),
                        Semantics::new(AccessRole::Button),
                    )
                }
            }
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        if self.items.is_empty() {
            label(
                c,
                self.bounds,
                if self.valid() {
                    "No guests"
                } else {
                    "Invalid time range"
                },
                t.type_scale.copy,
                p.muted,
                true,
            );
            return;
        }
        let f = locale::current();
        for b in &self.items {
            let r = b.rect;
            let hover = self.hover.filter(|a| a.0 == b.part);
            let corners = CornerRadii::all(t.radii.sm);
            if self.pressed == Some(b.part) {
                c.fill_rounded_rect(r, corners, p.press)
            } else if hover.is_some() {
                c.fill_rounded_rect(r, corners, p.hover)
            }
            let Target::Person(i) = b.part else {
                label(
                    c,
                    r,
                    match (self.narrow, b.part == Target::Page(true)) {
                        (true, true) => "Next",
                        (true, false) => "Back",
                        (false, true) => "Next guests",
                        (false, false) => "Previous guests",
                    },
                    t.type_scale.copy,
                    p.text,
                    true,
                );
                continue;
            };
            let row = &self.rows[i];
            let active = self.active == i && ctx.is_focused(self.id);
            let detail = hover
                .map(|a| a.1)
                .or_else(|| active.then_some(self.interval))
                .and_then(|j| row.intervals.get(j));
            let status =
                detail.map_or_else(|| row.status().to_owned(), |v| f.time_range(v.start, v.end));
            let strip = b.strip;
            let extent = s.s8 * 4.;
            let (name_rect, status_rect) = if self.narrow {
                let width = crate::font::measure_text(
                    &status,
                    t.type_scale.label,
                    crate::FontWeight::Medium,
                )
                .width
                .min(r.width * 0.6);
                let h = strip.y - r.y;
                (
                    Rect::new(r.x + s.s2, r.y, r.width - width - s.s6, h),
                    Rect::new(r.right() - width - s.s2, r.y, width, h),
                )
            } else {
                (
                    Rect::new(r.x + s.s2, r.y, extent - s.s2, r.height),
                    Rect::new(strip.right() + s.s2, r.y, extent - s.s2, r.height),
                )
            };
            label(c, name_rect, &row.name, t.type_scale.copy, p.text, false);
            label(c, status_rect, &status, t.type_scale.label, p.text, false);
            let curve = CornerRadii::all(t.radii.xs);
            c.fill_rounded_rect(strip, curve, p.surface_sunken);
            if row.status != BusyStatus::Free {
                c.stroke_dashed_rounded_rect(strip, curve, t.border_width(), p.muted, s.s1, s.s1);
            }
            if !row.intervals.is_empty() {
                let x = |m: u16| {
                    strip.x
                        + strip.width * f32::from(m - self.window.start) / self.window.len() as f32
                };
                for interval in &row.intervals {
                    let start = x(interval.start);
                    let area = Rect::new(start, strip.y, x(interval.end) - start, strip.height);
                    c.fill_rounded_rect(area, curve, data_color(t, 0));
                    if detail == Some(interval) {
                        c.stroke_rounded_rect(area, curve, t.focus_width, p.text)
                    }
                }
            }
            if active && ctx.is_focus_visible(self.id) {
                c.draw_focus_ring(
                    r.inset(Insets::all(t.focus_width + t.focus_offset)),
                    corners,
                    t.focus_width,
                    t.focus_offset,
                    p.focus,
                )
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(pos);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(pos).map(|a| a.0);
                if self.pressed.is_none() {
                    return EventResponse::IGNORED;
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let Some(part) = self.pressed.take() else {
                    return EventResponse::IGNORED;
                };
                if let Some((_, j)) = self.hit(pos).filter(|a| a.0 == part) {
                    self.choose(part, j, true)
                }
            }
            Event::KeyDown { key, .. }
                if !self.items.is_empty() && ctx.is_focused(self.id) && self.keyboard(key) => {}
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                return EventResponse::IGNORED;
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(part) = self.items.iter().find(|r| r.id == id).map(|r| r.part) {
            if matches!(action, AccessAction::Press | AccessAction::Focus) {
                if matches!(part, Target::Person(_)) || *action == AccessAction::Press {
                    self.choose(part, 0, *action == AccessAction::Press);
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
