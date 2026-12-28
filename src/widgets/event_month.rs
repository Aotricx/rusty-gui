//! Six-week event calendar with a selected-day agenda on narrow screens.
use super::{
    label, line_label,
    phone::{Leaf, turned},
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, DaySegment, Event, EventResponse,
    FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, SegmentState, Semantics,
    SimpleDate, Size, UiContext, Widget, WidgetId, WidgetRole, data_color, locale,
};
use std::cmp::Reverse;

/// Host request from the month calendar.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MonthAction {
    /// Open an empty draft on this day.
    Create(SimpleDate),
    /// Open an occurrence by key and local slice date.
    Open(String, SimpleDate),
    /// Show the full day or week. The count is the number of hidden items.
    More(SimpleDate, usize),
}

impl DaySegment {
    pub(super) fn caption(&self) -> String {
        let state = match self.state {
            SegmentState::Pending => "Pending · ",
            SegmentState::Cancelled => "Cancelled · ",
            SegmentState::Declined => "Declined · ",
            SegmentState::Scheduled => "",
        };
        let title = if self.title.trim().is_empty() {
            "Untitled event"
        } else {
            self.title.as_str()
        };
        format!("{state}{}", crate::untrusted::display_text(title))
    }
    pub(super) fn when(&self) -> String {
        if self.is_all_day() {
            "All day".to_owned()
        } else {
            locale::current().time_range(self.start(), self.end())
        }
    }
    pub(super) fn name(&self) -> String {
        format!(
            "{}, {}, {}",
            self.caption(),
            locale::current().full_date(self.date()),
            self.when()
        )
    }
    pub(super) fn chip(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        r: Rect,
        block_label: Option<Rect>,
        hot: bool,
    ) {
        let block = block_label.is_some();
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let tone = data_color(t, self.source);
        let bg = if hot {
            p.press
        } else if self.is_all_day() || block {
            p.surface.mix(tone, 0.16)
        } else {
            p.surface
        };
        let ink = if tone.contrast_ratio(bg) >= 3. {
            tone
        } else {
            tone.mix(p.text, 0.55)
        };
        let corners = CornerRadii::all(t.radii.xs);
        c.push_clip(r);
        c.fill_rounded_rect(r, corners, bg);
        if block || self.is_all_day() {
            c.fill_rounded_rect(Rect::new(r.x, r.y, s.s1, r.height), corners, ink)
        } else {
            c.fill_circle(Point::new(r.x + s.s1, r.center().y), s.s0_5, ink)
        }
        let a = block_label.unwrap_or(r).inset(Insets::symmetric(s.s2, 0.));
        let title = self.caption();
        let size = t.type_scale.label;
        let line = crate::font::line_height(size);
        if block && !self.is_all_day() && a.height >= line * 2. {
            let top = Rect::new(
                a.x,
                a.y + s.s1.min((a.height - 2. * line) / 2.),
                a.width,
                line,
            );
            label(c, top, &title, size, p.text, false);
            let mut time = self.when();
            if crate::font::measure_text(&time, size, FontWeight::Medium).width > a.width {
                time = locale::current().minutes(self.start());
            }
            label(
                c,
                Rect {
                    y: top.bottom(),
                    ..top
                },
                &time,
                size,
                p.text,
                false,
            );
        } else if self.is_all_day() || block {
            label(c, a, &title, size, p.text, false)
        } else {
            let at = locale::current().minutes(self.start());
            label(c, a, &format!("{at}  {title}"), size, p.text, false);
        }
        c.pop_clip();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Day(SimpleDate),
    Item(usize),
    More(SimpleDate, usize),
    Add,
    Turn(i32),
}
struct Target {
    id: WidgetId,
    rect: Rect,
    part: Part,
}
/// An actionable month. Supply occurrence slices for all six weeks, including adjacent days.
pub struct EventMonth {
    id: WidgetId,
    bounds: Rect,
    cursor: SimpleDate,
    today: SimpleDate,
    first: u8,
    rows: Vec<DaySegment>,
    targets: Vec<Target>,
    active: Part,
    pressed: Option<Part>,
    hover: Option<Part>,
    cells: Vec<(Rect, SimpleDate)>,
    action: Option<MonthAction>,
    narrow: bool,
    leaf: Leaf,
    head: f32,
    week: f32,
}
impl EventMonth {
    /// Start at the given date, with weeks beginning on Monday.
    #[must_use]
    pub fn new(anchor: SimpleDate) -> Self {
        let today = SimpleDate::today();
        let cursor = SimpleDate::new(anchor.year, anchor.month, anchor.day).unwrap_or(today);
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            cursor,
            today,
            first: 1,
            rows: vec![],
            targets: vec![],
            active: Part::Day(cursor),
            pressed: None,
            hover: None,
            cells: vec![],
            action: None,
            narrow: false,
            leaf: Leaf::default(),
            head: 0.,
            week: 0.,
        }
    }
    /// Choose the first weekday (Sunday is zero).
    #[must_use]
    pub fn with_first_day(mut self, weekday: u8) -> Self {
        self.first = weekday % 7;
        self
    }
    /// Set the local day marker, for example after midnight.
    pub fn set_today(&mut self, day: SimpleDate) {
        self.today = day
    }
    /// Set the highlighted date and show its month.
    pub fn set_date(&mut self, day: SimpleDate) {
        if SimpleDate::new(day.year, day.month, day.day).is_some() {
            self.cursor = day;
            self.active = Part::Day(day);
        }
    }
    /// Selected local day.
    pub fn cursor(&self) -> SimpleDate {
        self.cursor
    }
    /// First date of the visible six-week grid.
    pub fn first_date(&self) -> SimpleDate {
        let start = SimpleDate {
            day: 1,
            ..self.cursor
        };
        start.add_days(-i32::from((start.weekday() + 7 - self.first) % 7))
    }
    /// Replace the local occurrences, retaining keyboard selection by key.
    pub fn set_segments(&mut self, mut rows: Vec<DaySegment>) {
        rows.sort_by(|a, b| {
            (
                a.date(),
                !a.is_all_day(),
                a.start(),
                Reverse(a.end()),
                a.key(),
            )
                .cmp(&(
                    b.date(),
                    !b.is_all_day(),
                    b.start(),
                    Reverse(b.end()),
                    b.key(),
                ))
        });
        self.active = self
            .focused_key()
            .and_then(|key| {
                rows.iter()
                    .position(|s| s.date() == self.cursor && s.key() == key)
            })
            .map_or(Part::Day(self.cursor), Part::Item);
        self.rows = rows;
        self.targets.clear();
        self.cells.clear();
        self.pressed = None;
        self.hover = None;
    }
    /// Occurrence under the keyboard cursor, if any.
    pub fn focused_key(&self) -> Option<&str> {
        if let Part::Item(i) = self.active {
            Some(self.rows[i].key())
        } else {
            None
        }
    }
    /// Consume one open, create or overflow request.
    pub fn take_action(&mut self) -> Option<MonthAction> {
        self.action.take()
    }
    fn range(&self, d: SimpleDate) -> std::ops::Range<usize> {
        self.rows.partition_point(|r| r.date() < d)..self.rows.partition_point(|r| r.date() <= d)
    }
    fn day(&self, part: Part) -> Option<SimpleDate> {
        match part {
            Part::Day(d) | Part::More(d, _) => Some(d),
            Part::Item(i) => Some(self.rows[i].date()),
            _ => None,
        }
    }
    fn select(&mut self, part: Part) {
        if let Some(d) = self.day(part) {
            self.cursor = d
        }
        self.active = part
    }
    fn activate(&mut self, part: Part) {
        self.select(part);
        self.action = Some(match part {
            Part::Turn(n) => {
                self.set_date(self.cursor.add_months(n));
                return;
            }
            Part::Day(_) if self.narrow => return,
            Part::Day(d) => MonthAction::Create(d),
            Part::Add => MonthAction::Create(self.cursor),
            Part::Item(i) => MonthAction::Open(self.rows[i].key().into(), self.cursor),
            Part::More(d, n) => MonthAction::More(d, n),
        });
    }
    fn hit(&self, pos: Point) -> Option<Part> {
        self.targets
            .iter()
            .find(|t| t.rect.contains_half_open(pos))
            .map(|t| t.part)
            .or_else(|| {
                self.cells
                    .iter()
                    .find(|(r, _)| r.contains_half_open(pos))
                    .map(|(_, d)| Part::Day(*d))
            })
    }
    fn tab(&mut self, back: bool) -> bool {
        let mut parts = vec![Part::Day(self.cursor)];
        parts.extend(self.targets.iter().map(|t| t.part).filter(|p| {
            matches!(p, Part::Add | Part::Turn(_))
                || !matches!(p, Part::Day(_)) && self.day(*p) == Some(self.cursor)
        }));
        let i = parts.iter().position(|p| *p == self.active).unwrap_or(0);
        let next = if back { i.wrapping_sub(1) } else { i + 1 };
        self.active = parts.get(next).copied().unwrap_or(parts[0]);
        next < parts.len()
    }
}

impl Widget for EventMonth {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let h = ctx.control_height() + t.spacing.s2;
        let narrow = ctx.compact || c.max_width < t.spacing.s8 * 21.;
        let weeks = (42. / columns(c.max_width, ctx) as f32).ceil();
        let rows = if narrow {
            h * (weeks + 1. + self.range(self.cursor).len().min(4) as f32)
        } else {
            6. * (t.control_heights.xs * 5. + t.spacing.s2)
        };
        c.constrain(Size::new(
            c.max_width.min(t.spacing.s8 * 36.),
            rows + h + t.control_heights.sm,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let f = locale::current();
        let mut root =
            LayoutNode::new(self.id, f.month_year(self.cursor), WidgetRole::Container, r);
        let old = std::mem::take(&mut self.targets);
        self.cells.clear();
        let mut targets = vec![];
        let mut add = |part: Part, rect: Rect, name: String| {
            if rect.is_empty() {
                return;
            }
            let id = old
                .iter()
                .find(|a| a.part == part)
                .map_or_else(WidgetId::next, |a| a.id);
            targets.push(Target { id, rect, part });
            let selected = part == Part::Day(self.cursor);
            root.children.push(
                LayoutNode::new(id, &name, WidgetRole::Control, rect)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(name)
                            .selected(selected),
                    )
                    .with_contrast(t.palette.text, t.palette.surface, false),
            );
        };
        let hit = if ctx.compact {
            t.control_heights.touch
        } else {
            t.control_heights.xs
        };
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        self.head = ctx.control_height() + s.s2;
        let cols = columns(r.width, ctx);
        let lines = (42. / cols as f32).ceil();
        self.week = if cols == 7 { t.control_heights.sm } else { 0. };
        self.narrow = ctx.compact || r.width < s.s8 * 21.;
        let y = r.y + self.head + self.week;
        let available = r.bottom() - y;
        let h = if self.narrow {
            let spare = available - lines * hit;
            let actions = if spare >= 2. * hit + gap {
                2. * hit + gap
            } else {
                hit
            };
            (hit + gap).min((available - actions) / lines)
        } else {
            available / lines
        };
        if h < hit || r.width < hit {
            return root;
        }
        let step = r.width / cols as f32;
        let gx = if self.narrow {
            gap.min((step - hit).max(0.))
        } else {
            0.
        };
        let gy = if self.narrow {
            gap.min((h - hit).max(0.))
        } else {
            0.
        };
        let first = self.first_date();
        for i in 0..42 {
            let day = first.add_days(i);
            if i > 0 && day == first.add_days(i - 1) {
                break;
            }
            let col = i % cols;
            let row = i / cols;
            let cell = Rect::new(
                r.x + step * col as f32 + gx / 2.,
                y + h * row as f32,
                step - gx,
                h - gy,
            );
            let range = self.range(day);
            if !self.narrow {
                self.cells.push((cell, day));
            }
            let slots = if self.narrow {
                0
            } else {
                ((h - hit - s.s1) / hit).floor().max(0.) as usize
            };
            let count = range
                .len()
                .min(3)
                .min(slots.saturating_sub(usize::from(range.len() > slots.min(3))));
            let extra = usize::from(range.len() > count && slots > count);
            let top = if count + extra == 0 {
                cell.height
            } else {
                hit + s.s1
            };
            add(
                Part::Day(day),
                Rect {
                    height: top,
                    ..cell
                },
                f.full_date(day),
            );
            for (j, index) in range.clone().take(count).enumerate() {
                let rect = Rect::new(
                    cell.x + s.s0_5,
                    cell.y + top + hit * j as f32,
                    cell.width - s.s1,
                    hit,
                );
                add(Part::Item(index), rect, self.rows[index].name());
            }
            if extra > 0 {
                let n = range.len() - count;
                let rect = Rect::new(
                    cell.x + s.s0_5,
                    cell.y + top + hit * count as f32,
                    cell.width - s.s1,
                    hit,
                );
                add(
                    Part::More(day, n),
                    rect,
                    format!("{n} more on {}", f.full_date(day)),
                )
            }
        }
        if self.narrow {
            let y = y + h * lines;
            let stride = hit + gap;
            let slots = ((r.bottom() - y + gap) / stride).floor().max(0.) as usize;
            let range = self.range(self.cursor);
            let rows = slots.saturating_sub(1);
            let count = range
                .len()
                .min(rows.saturating_sub(usize::from(range.len() > rows)));
            let margin = s.s4.min((r.width - hit) * 0.5);
            let list = r.inset(Insets::symmetric(margin, 0.));
            let rect = |i: usize| Rect::new(list.x, y + stride * i as f32, list.width, hit);
            if slots > 0 {
                add(
                    Part::Add,
                    rect(0),
                    format!("New event · {}", f.full_date(self.cursor)),
                )
            }
            for (j, i) in range.clone().take(count).enumerate() {
                add(Part::Item(i), rect(j + 1), self.rows[i].name())
            }
            if range.len() > count && rows > count {
                let n = range.len() - count;
                add(
                    Part::More(self.cursor, n),
                    rect(count + 1),
                    format!("{n} more on {}", f.full_date(self.cursor)),
                );
            }
        }
        for (n, x, name) in [
            (-1, r.x, "Previous month"),
            (1, r.right() - ctx.control_height(), "Next month"),
        ] {
            add(
                Part::Turn(n),
                Rect::new(x, r.y, ctx.control_height(), ctx.control_height()),
                name.into(),
            )
        }
        self.targets = targets;
        if !self.targets.iter().any(|a| a.part == self.active) {
            self.active = Part::Day(self.cursor)
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.bounds;
        c.push_clip(r);
        c.fill_rect(r, p.surface);
        let head = Rect {
            height: ctx.control_height(),
            ..r
        }
        .inset(Insets::symmetric(ctx.control_height(), 0.));
        let month = locale::current().month_year(self.cursor);
        let weight = FontWeight::SemiBold;
        let size = super::reading_size(&month, t.type_scale.heading, weight, head.width);
        line_label(c, head, &month, size, weight, p.text, true);
        let w = r.width / 7.;
        let split = columns(r.width, ctx) < 7;
        let strip = Rect::new(r.x, r.y + self.head, w, self.week);
        if !split {
            for i in 0..7 {
                label(
                    c,
                    Rect {
                        x: r.x + w * i as f32,
                        ..strip
                    },
                    WEEK[(self.first as usize + i) % 7],
                    t.type_scale.label,
                    p.muted,
                    true,
                )
            }
        }
        for a in &self.targets {
            let rect = a.rect;
            let hot = Some(a.part) == self.hover || Some(a.part) == self.pressed;
            let bg = if Some(a.part) == self.pressed {
                p.press
            } else {
                p.hover
            };
            let corners = CornerRadii::all(t.radii.sm);
            if hot {
                c.fill_rounded_rect(rect, corners, bg)
            }
            match a.part {
                Part::Day(d) => {
                    let selected = d == self.cursor;
                    let today = d == self.today;
                    let size = t.control_heights.xs;
                    let mid = if split {
                        Point::new(rect.center().x, rect.center().y + s.s1_5)
                    } else if self.narrow {
                        rect.center()
                    } else {
                        Point::new(rect.x + s.s4, rect.y + s.s0_5 + size / 2.)
                    };
                    let badge = Rect::new(mid.x - size / 2., mid.y - size / 2., size, size);
                    if !self.narrow {
                        c.fill_rect(
                            Rect {
                                height: t.border_width(),
                                ..rect
                            },
                            p.border_subtle,
                        );
                    }
                    if selected {
                        c.fill_circle(mid, size / 2., p.accent)
                    }
                    if today {
                        c.stroke_rounded_rect(
                            badge,
                            CornerRadii::all(size / 2.),
                            t.focus_width,
                            if selected {
                                p.accent_text
                            } else {
                                p.accent_ink
                            },
                        )
                    }
                    let fg = if selected {
                        p.accent_text
                    } else if d.month != self.cursor.month {
                        p.muted
                    } else {
                        p.text
                    };
                    label(c, badge, &d.day.to_string(), t.type_scale.copy, fg, true);
                    let range = self.range(d);
                    if self.narrow && !range.is_empty() {
                        let count = range.len().min(3);
                        for (j, i) in range.take(count).enumerate() {
                            c.fill_circle(
                                Point::new(
                                    mid.x + (j as f32 - (count - 1) as f32 / 2.) * s.s1_5,
                                    mid.y + if split { s.s3 } else { s.s4 },
                                ),
                                s.s0_5,
                                data_color(t, self.rows[i].source),
                            )
                        }
                    }
                    if split {
                        label(
                            c,
                            Rect {
                                height: t.spacing.s4,
                                ..rect
                            },
                            WEEK[d.weekday() as usize],
                            t.type_scale.label,
                            p.muted,
                            true,
                        )
                    }
                }
                Part::Item(i) => self.rows[i].chip(
                    c,
                    ctx,
                    rect.inset(Insets::symmetric(0., t.border_width())),
                    None,
                    hot,
                ),
                Part::More(_, n) => label(
                    c,
                    rect.inset(Insets::symmetric(s.s2, 0.)),
                    &format!("+{n} more"),
                    t.type_scale.label,
                    p.muted,
                    false,
                ),
                Part::Add => {
                    if !hot {
                        c.fill_rounded_rect(rect, corners, p.surface_sunken)
                    }
                    let words = format!(
                        "+  New event · {}",
                        locale::current().month_day(self.cursor)
                    );
                    let size = super::reading_size(
                        &words,
                        t.type_scale.copy,
                        FontWeight::Medium,
                        rect.width - 2. * s.s2,
                    );
                    label(c, rect, &words, size, p.text, true)
                }
                Part::Turn(n) => {
                    let mid = rect.center();
                    for y in [-s.s1, s.s1] {
                        c.draw_line(
                            Point::new(mid.x - n as f32 * s.s0_5, mid.y + y),
                            Point::new(mid.x + n as f32 * s.s0_5, mid.y),
                            t.focus_width,
                            p.text,
                        )
                    }
                }
            }
            if a.part == self.active && ctx.is_focus_visible(self.id) {
                c.draw_focus_ring(
                    rect.inset(Insets::all(t.focus_offset + t.focus_width)),
                    corners,
                    t.focus_width,
                    t.focus_offset,
                    p.focus,
                )
            }
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(n) = self.leaf.swipe(e, self.bounds) {
            self.set_date(self.cursor.add_months(n));
            return turned(n);
        }
        match *e {
            Event::PointerDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                self.pressed = self.hit(pos);
                if self.pressed.is_none() {
                    return EventResponse::IGNORED;
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(pos);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let Some(part) = self.pressed.take() else {
                    return EventResponse::IGNORED;
                };
                if self.hit(pos) == Some(part) {
                    self.activate(part)
                }
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let d = self.cursor;
                match key {
                    Key::Enter | Key::Character(' ') => self.activate(self.active),
                    Key::ArrowUp => self.set_date(d.add_days(-7)),
                    Key::ArrowDown => self.set_date(d.add_days(7)),
                    Key::ArrowLeft => self.set_date(d.add_days(-1)),
                    Key::ArrowRight => self.set_date(d.add_days(1)),
                    Key::PageUp => self.set_date(d.add_months(-1)),
                    Key::PageDown => self.set_date(d.add_months(1)),
                    Key::Tab if self.tab(modifiers.shift) => {}
                    Key::Escape => self.set_date(d),
                    _ => return EventResponse::IGNORED,
                }
            }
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
        if let Some(part) = self.targets.iter().find(|t| t.id == id).map(|t| t.part) {
            match action {
                AccessAction::Press => self.activate(part),
                AccessAction::Focus => self.select(part),
                _ => return EventResponse::IGNORED,
            }
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
const WEEK: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

// If a pane cannot hold seven touch targets, reflow the dates in
// chronological order with the weekday above each number.
fn columns(width: f32, ctx: &UiContext<'_>) -> i32 {
    let t = ctx.theme;
    if !ctx.compact || width >= 7. * t.control_heights.touch {
        7
    } else {
        (((width + t.spacing.touch_gap) / (t.control_heights.touch + t.spacing.touch_gap)).floor()
            as i32)
            .clamp(1, 6)
    }
}
