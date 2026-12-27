//! A scrollable civil-day schedule with pinned dates and all-day occurrences.
use super::{ScheduleIntent, TimeGesture, label, line_label};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, DaySegment, Event, EventResponse,
    FontWeight, Insets, Key, LayoutNode, MouseButton, OverlapPolicy, Point, Rect, Semantics,
    SimpleDate, Size, UiContext, Widget, WidgetId, WidgetRole, arrange_day, font, locale,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

/// A minute in the caller's display zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimeSlot {
    /// Local calendar date.
    pub date: SimpleDate,
    /// Minute after midnight, from 0 to 1439.
    pub minute: u16,
}
impl TimeSlot {
    /// Make a cursor position, clamping to the last minute of the day.
    pub fn new(date: SimpleDate, minute: u16) -> Self {
        Self {
            date,
            minute: minute.min(1439),
        }
    }
}

/// A request for the host to open part of a schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GridHit {
    /// Empty space at the snapped start time.
    Slot(TimeSlot),
    /// Open the occurrence with this key on this date.
    Event(String, SimpleDate),
    /// Open the full agenda on this day.
    Agenda(SimpleDate),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Item(usize),
    Agenda(SimpleDate),
    Turn(i32),
    More(SimpleDate),
}
#[derive(Clone, Copy)]
enum KeyEdit {
    Slot,
    // Unlike the visible slot cursor, the exclusive end can reach 24:00.
    Resize(u16),
}
struct Block {
    part: Part,
    id: WidgetId,
    rect: Rect,
    hit: Rect,
}
struct Placement {
    index: usize,
    col: usize,
    span: usize,
    count: usize,
}

/// One or more dates on a shared minute scale. Give the grid the page's
/// available height. It scrolls the hours while keeping the dates fixed.
pub struct TimeGrid {
    id: WidgetId,
    slot_id: WidgetId,
    days: Vec<SimpleDate>,
    shown: Vec<SimpleDate>,
    gaps: BTreeMap<SimpleDate, Range<u16>>,
    rows: Vec<DaySegment>,
    lanes: BTreeMap<SimpleDate, Vec<Placement>>,
    bands: BTreeMap<SimpleDate, Vec<usize>>,
    now: Option<TimeSlot>,
    cursor: TimeSlot,
    initial: bool,
    scroll: f32,
    hour: f32,
    bounds: Rect,
    view: Rect,
    head: f32,
    col: f32,
    blocks: Vec<Block>,
    active: Option<Part>,
    pressed: Option<GridHit>,
    hover: Option<Part>,
    action: Option<GridHit>,
    step: u16,
    gesture: TimeGesture,
    origin: Option<Point>,
    dragging: bool,
    keyboard: Option<KeyEdit>,
    intent: Option<ScheduleIntent>,
}
impl TimeGrid {
    /// Use the supplied day order. Invalid and repeated days are ignored.
    #[must_use]
    pub fn new(days: impl IntoIterator<Item = SimpleDate>) -> Self {
        let mut seen = BTreeSet::new();
        let days: Vec<_> = days
            .into_iter()
            .filter(|d| SimpleDate::new(d.year, d.month, d.day).is_some() && seen.insert(*d))
            .collect();
        let day = days.first().copied().unwrap_or_else(SimpleDate::today);
        Self {
            id: WidgetId::next(),
            slot_id: WidgetId::next(),
            days,
            shown: vec![],
            gaps: BTreeMap::new(),
            rows: vec![],
            lanes: BTreeMap::new(),
            bands: BTreeMap::new(),
            now: None,
            cursor: TimeSlot::new(day, 540),
            initial: true,
            scroll: 0.,
            hour: 0.,
            bounds: Rect::ZERO,
            view: Rect::ZERO,
            head: 0.,
            col: 0.,
            blocks: vec![],
            active: None,
            pressed: None,
            hover: None,
            action: None,
            step: 30,
            gesture: TimeGesture::new(30),
            origin: None,
            dragging: false,
            keyboard: None,
            intent: None,
        }
    }
    /// Set the selection and drag increment in minutes (default 30).
    #[must_use]
    pub fn with_step(mut self, minutes: u16) -> Self {
        self.step = minutes.clamp(1, 1440);
        self.gesture = TimeGesture::new(self.step);
        self
    }
    /// Show the local minutes skipped by a forward clock change, for example
    /// `120..180` for 02:00 to 03:00. An empty range clears only this date.
    /// The app supplies the transition and validates proposed times before saving.
    pub fn set_gap(&mut self, date: SimpleDate, minutes: Range<u16>) {
        let gap = minutes.start..minutes.end.min(1440);
        if gap.is_empty() {
            self.gaps.remove(&date);
        } else {
            self.gaps.insert(date, gap);
        }
        self.skip_gap(false);
    }

    // Keep the shared time scale, but only stop on real slots. At a day
    // boundary there may be a valid slot on just one side of the gap.
    fn skip_gap(&mut self, back: bool) {
        let Some(gap) = self.gaps.get(&self.cursor.date) else {
            return;
        };
        if gap.contains(&self.cursor.minute) {
            let next = gap.end.div_ceil(self.step) * self.step;
            self.cursor.minute = if (back && gap.start > 0) || next >= 1440 {
                gap.start.saturating_sub(1) / self.step * self.step
            } else {
                next
            };
        }
    }

    fn gap_rect(&self, date: SimpleDate) -> Option<Rect> {
        let gap = self.gaps.get(&date)?;
        let top = self.y(gap.start);
        Rect::new(self.x(date)?, top, self.col, self.y(gap.end) - top).intersection(&self.view)
    }

    // An appointment stays one target across a clock change. Keep its
    // caption on the larger visible side of the missing hour.
    fn label_area(&self, date: SimpleDate, rect: Rect) -> Rect {
        let Some(gap) = self.gap_rect(date).and_then(|g| g.intersection(&rect)) else {
            return rect;
        };
        let above = gap.y - rect.y;
        let below = rect.bottom() - gap.bottom();
        if above >= below {
            Rect {
                height: above,
                ..rect
            }
        } else {
            Rect {
                y: gap.bottom(),
                height: below,
                ..rect
            }
        }
    }

    fn in_gap(&self, p: Point) -> bool {
        !self.gaps.is_empty()
            && self
                .shown
                .iter()
                .any(|&date| self.gap_rect(date).is_some_and(|r| r.contains_half_open(p)))
    }
    /// Current proposal during a drag or keyboard edit.
    pub fn preview(&self) -> Option<&ScheduleIntent> {
        self.gesture.preview()
    }
    /// Consume a proposed change. A slot click can also be read with `take_action`.
    pub fn take_intent(&mut self) -> Option<ScheduleIntent> {
        if matches!(self.action, Some(GridHit::Slot(_))) {
            self.action = None;
        }
        self.intent.take()
    }
    /// Abandon selection on capture loss. Replacing the events also cancels.
    pub fn cancel(&mut self) {
        self.gesture.cancel();
        self.pressed = None;
        self.origin = None;
        self.dragging = false;
        self.keyboard = None;
    }
    fn commit(&mut self) {
        if let Some(intent) = self.gesture.finish() {
            self.intent = Some(intent);
        }
        self.cancel()
    }
    fn grab(&mut self, index: usize, at: TimeSlot, resize: bool) -> bool {
        let row = &self.rows[index];
        if !row.editable() {
            return false;
        }
        // An occurrence split at midnight still moves as one appointment.
        let mut parts = self
            .rows
            .iter()
            .filter(|s| s.key() == row.key() && !s.is_all_day());
        let Some(first) = parts.next() else {
            return false;
        };
        let mut last = first;
        for part in parts {
            if !part.editable()
                || part.start() != 0
                || last.end() != 1440
                || part.date() != last.date().add_days(1)
            {
                return false;
            }
            last = part;
        }
        if !first.editable() || resize && last.date() != row.date() {
            return false;
        }
        self.gesture.grab_range(first, last, at, resize)
    }
    fn start_drag(&mut self, p: Point, ctx: &UiContext<'_>) {
        self.origin = Some(p);
        if let Some(Part::Item(i)) = self.block(p).map(|b| b.part) {
            let row = &self.rows[i];
            let end = self.y(row.end());
            let grip = if ctx.compact {
                ctx.theme.spacing.s4
            } else {
                ctx.theme.spacing.s2
            };
            let edge = p.y >= end - grip.min((end - self.y(row.start())) / 3.)
                && !self
                    .rows
                    .iter()
                    .any(|s| s.key() == row.key() && s.date() > row.date());
            self.grab(i, TimeSlot::new(row.date(), self.minute(p)), edge);
        } else if let Some(GridHit::Slot(slot)) = self.pressed {
            self.gesture.begin(slot)
        }
    }
    fn drag(&mut self, p: Point, ctx: &UiContext<'_>) {
        let Some(origin) = self.origin else { return };
        if !self.dragging && (p.x - origin.x).hypot(p.y - origin.y) < ctx.theme.spacing.s1 {
            return;
        }
        self.dragging = true;
        if let Some(mut slot) = self.slot(p) {
            slot.minute = self.minute(p);
            self.gesture.update(slot)
        }
    }
    fn resize_to(&mut self, minute: u16) {
        let back = minute < self.cursor.minute;
        self.cursor.minute = minute.min(1439);
        self.skip_gap(back);
        let minute = if minute == 1440 {
            minute
        } else {
            self.cursor.minute
        };
        self.keyboard = Some(KeyEdit::Resize(minute));
        self.active = None;
        self.follow();
        self.gesture.update(if minute == 1440 {
            TimeSlot::new(self.cursor.date.add_days(1), 0)
        } else {
            self.cursor
        });
    }
    fn edit_key(&mut self, key: Key) -> bool {
        if key == Key::Escape && (self.origin.is_some() || self.keyboard.is_some()) {
            self.cancel();
            return true;
        }
        if let Some(edit) = self.keyboard {
            match (edit, key) {
                (_, Key::Enter | Key::Character(' ')) => self.commit(),
                (KeyEdit::Resize(end), Key::ArrowDown) => {
                    self.resize_to((end + self.step).min(1440))
                }
                (KeyEdit::Resize(end), Key::ArrowUp) => {
                    self.resize_to(end.saturating_sub(self.step))
                }
                (_, Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight) => {
                    self.key(key, false);
                    match edit {
                        KeyEdit::Resize(end) => self.resize_to(end),
                        KeyEdit::Slot => self.gesture.update(self.cursor),
                    }
                }
                (_, Key::Tab) => {
                    self.cancel();
                    return false;
                }
                _ => return false,
            }
            return true;
        }
        if key == Key::Character(' ') && self.active.is_none() && !self.shown.is_empty() {
            self.gesture.begin(self.cursor);
            self.keyboard = Some(KeyEdit::Slot);
            return true;
        }
        if let (Some(Part::Item(i)), Key::Character(ch @ ('m' | 'r'))) = (self.active, key) {
            let row = &self.rows[i];
            let resize = ch == 'r';
            let minute = if resize { row.end() } else { row.start() };
            let at = TimeSlot::new(row.date(), minute);
            if self.grab(i, at, resize) {
                self.cursor = at;
                if resize {
                    self.resize_to(minute);
                } else {
                    self.keyboard = Some(KeyEdit::Slot);
                    self.follow();
                }
                return true;
            }
        }
        false
    }
    fn paint_preview(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let Some(intent) = self.preview() else { return };
        let (start, end) = intent.interval();
        let t = ctx.theme;
        let p = &t.palette;
        c.push_clip(self.view);
        for &day in &self.shown {
            if day < start.date || day > end.date {
                continue;
            }
            let Some(x) = self.x(day) else { continue };
            let a = if day == start.date { start.minute } else { 0 };
            let b = if day == end.date { end.minute } else { 1440 };
            if a >= b {
                continue;
            }
            let r = Rect::new(
                x,
                self.y(a),
                self.col,
                (self.y(b) - self.y(a)).max(t.control_heights.xs),
            );
            let corners = CornerRadii::all(t.radii.xs);
            c.fill_rounded_rect(r, corners, p.surface.mix(p.accent, 0.18));
            c.stroke_rounded_rect(r, corners, t.focus_width, p.focus);
            label(
                c,
                self.label_area(day, r),
                &locale::current().time_range(a, b),
                t.type_scale.label,
                p.text,
                true,
            )
        }
        c.pop_clip();
    }
    /// Replace events. Plan horizontal overlap once, independently of scrolling.
    pub fn set_segments(&mut self, mut rows: Vec<DaySegment>) {
        rows.sort_by(|a, b| {
            (a.date(), a.start(), std::cmp::Reverse(a.end()), a.key()).cmp(&(
                b.date(),
                b.start(),
                std::cmp::Reverse(b.end()),
                b.key(),
            ))
        });
        self.lanes.clear();
        self.bands.clear();
        for (i, s) in rows.iter().enumerate().filter(|(_, s)| s.is_all_day()) {
            self.bands.entry(s.date()).or_default().push(i);
        }
        for (lane, (index, s)) in arrange_day(&rows)
            .iter()
            .zip(rows.iter().enumerate().filter(|(_, r)| !r.is_all_day()))
        {
            self.lanes.entry(s.date()).or_default().push(Placement {
                index,
                col: lane.column,
                count: lane.count,
                span: lane.span,
            });
        }
        self.cancel();
        self.rows = rows;
        self.blocks.clear();
        self.pressed = None;
        self.hover = None;
        self.active = None;
    }
    /// Update the local time marker. Out-of-range minutes hide it. No timer is started.
    pub fn set_now(&mut self, date: SimpleDate, minute: u16) {
        self.now = (minute < 1440).then(|| TimeSlot::new(date, minute));
        if self.initial && self.days.contains(&date) {
            self.cursor.date = date;
            self.skip_gap(false);
        }
    }
    /// Select a supplied day. Narrow layouts show only this day.
    pub fn set_day(&mut self, date: SimpleDate) {
        if self.days.contains(&date) {
            self.cursor.date = date;
            self.skip_gap(false);
            self.active = None
        }
    }
    /// Put a given minute at the top, subject to the last page of hours.
    pub fn reveal(&mut self, minute: u16) {
        self.initial = false;
        self.cursor.minute = minute.min(1439);
        self.scroll = f32::from(self.cursor.minute);
        self.skip_gap(false);
        self.active = None
    }
    /// Current keyboard position.
    pub fn cursor(&self) -> TimeSlot {
        self.cursor
    }
    /// Visible timed area after layout, excluding pinned rows and the gutter.
    pub fn viewport(&self) -> Rect {
        self.view
    }
    /// Visible y coordinate of the current minute, if on screen.
    pub fn now_y(&self) -> Option<f32> {
        let now = self.now?;
        let y = self.y(now.minute);
        (self.shown.contains(&now.date) && y >= self.view.y && y < self.view.bottom()).then_some(y)
    }
    /// Consume the latest open or slot request.
    pub fn take_action(&mut self) -> Option<GridHit> {
        if matches!(self.action, Some(GridHit::Slot(_))) {
            self.intent = None;
        }
        self.action.take()
    }
    fn y(&self, minute: u16) -> f32 {
        self.view.y + (f32::from(minute) - self.scroll) * self.hour / 60.
    }
    fn minute(&self, p: Point) -> u16 {
        (self.scroll + (p.y - self.view.y) * 60. / self.hour)
            .floor()
            .clamp(0., 1439.) as u16
    }
    fn x(&self, date: SimpleDate) -> Option<f32> {
        self.shown
            .iter()
            .position(|d| *d == date)
            .map(|i| self.view.x + self.col * i as f32)
    }
    fn slot(&self, p: Point) -> Option<TimeSlot> {
        if !self.view.contains_half_open(p) || self.in_gap(p) {
            return None;
        }
        let d = *self.shown.get(((p.x - self.view.x) / self.col) as usize)?;
        let minute = self.minute(p) / self.step * self.step;
        (!self.gaps.get(&d).is_some_and(|gap| gap.contains(&minute)))
            .then_some(TimeSlot::new(d, minute))
    }
    fn block(&self, p: Point) -> Option<&Block> {
        if self.in_gap(p) {
            return None;
        }
        self.blocks
            .iter()
            .rev()
            .find(|b| b.rect.contains_half_open(p))
            .or_else(|| {
                self.blocks
                    .iter()
                    .filter(|b| b.hit.contains_half_open(p))
                    .min_by(|a, b| {
                        (p.y - a.rect.center().y)
                            .abs()
                            .total_cmp(&(p.y - b.rect.center().y).abs())
                    })
            })
    }
    fn target(&self, part: Part) -> GridHit {
        match part {
            Part::Item(i) => {
                let row = &self.rows[i];
                GridHit::Event(row.key().into(), row.date())
            }
            Part::Agenda(d) | Part::More(d) => GridHit::Agenda(d),
            Part::Turn(n) => GridHit::Agenda(self.neighbor(n)),
        }
    }
    /// Resolve a point, preferring painted blocks to enlarged hit targets.
    pub fn hit(&self, p: Point) -> Option<GridHit> {
        self.block(p)
            .map(|b| self.target(b.part))
            .or_else(|| self.slot(p).map(GridHit::Slot))
    }
    fn neighbor(&self, n: i32) -> SimpleDate {
        let i = self
            .days
            .iter()
            .position(|d| *d == self.cursor.date)
            .unwrap_or(0);
        self.days
            .get(i.saturating_add_signed(n as isize))
            .copied()
            .unwrap_or(self.cursor.date)
    }
    fn activate(&mut self, part: Part) {
        match part {
            Part::Turn(n) => self.set_day(self.neighbor(n)),
            _ => {
                self.active = Some(part);
                self.action = Some(self.target(part))
            }
        }
    }
    fn clamp_scroll(&mut self) {
        self.scroll = self
            .scroll
            .clamp(0., (1440. - self.view.height * 60. / self.hour).max(0.))
    }
    fn follow(&mut self) {
        self.scroll = self.scroll.min(f32::from(self.cursor.minute)).max(
            f32::from(self.cursor.minute + self.step.min(1440))
                - self.view.height * 60. / self.hour,
        );
        self.clamp_scroll()
    }
    fn name(&self, part: Part) -> String {
        match part {
            Part::Turn(n) => if n < 0 { "Previous day" } else { "Next day" }.into(),
            Part::Item(i) => self.rows[i].name(),
            Part::Agenda(d) => format!("Agenda · {}", locale::current().full_date(d)),
            Part::More(d) => format!("More events · {}", locale::current().full_date(d)),
        }
    }
    fn key(&mut self, key: Key, back: bool) -> bool {
        if self.shown.is_empty() {
            return false;
        }
        match key {
            Key::Enter | Key::Character(' ') => {
                if let Some(part) = self.active {
                    self.activate(part)
                } else {
                    self.action = Some(GridHit::Slot(self.cursor));
                    self.gesture.begin(self.cursor);
                    self.commit()
                }
                return true;
            }
            Key::Tab => {
                let from = self
                    .active
                    .and_then(|p| self.blocks.iter().position(|b| b.part == p));
                let to = if back {
                    from.and_then(|i| i.checked_sub(1))
                } else {
                    Some(from.map_or(0, |i| i + 1))
                };
                self.active = to.and_then(|i| self.blocks.get(i)).map(|b| b.part);
                return self.active.is_some() || back && from.is_some();
            }
            Key::ArrowLeft => self.set_day(self.neighbor(-1)),
            Key::ArrowRight => self.set_day(self.neighbor(1)),
            Key::ArrowDown => {
                self.cursor.minute = self
                    .cursor
                    .minute
                    .saturating_add(self.step)
                    .min(1439 / self.step * self.step)
            }
            Key::ArrowUp => self.cursor.minute = self.cursor.minute.saturating_sub(self.step),
            Key::Home => self.cursor.minute = 0,
            Key::End => self.cursor.minute = 1439 / self.step * self.step,
            Key::Escape => {}
            _ => return false,
        }
        self.skip_gap(matches!(key, Key::ArrowUp | Key::End));
        self.active = None;
        self.follow();
        true
    }
}
impl Widget for TimeGrid {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        // A phone page may already own vertical scrolling. Give it the
        // entire day when it can grow, including the pinned rows.
        let height = if ctx.compact {
            let band = self
                .bands
                .get(&self.cursor.date)
                .map_or(1, |v| v.len().clamp(1, 2));
            let stride = ctx.control_height() + s.touch_gap;
            (1 + band) as f32 * stride + 24. * (2. * ctx.theme.control_heights.md).max(2. * stride)
        } else {
            s.s8 * 22.
        };
        c.constrain(Size::new(c.max_width.min(s.s8 * 38.), height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let f = locale::current();
        let min = if ctx.compact {
            t.control_heights.touch
        } else {
            t.control_heights.xs
        };
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        self.hour = (2. * t.control_heights.md).max(2. * (min + gap));
        let mut root = LayoutNode::new(self.id, "Schedule", WidgetRole::Container, r)
            .with_overlap_policy(OverlapPolicy::AllowIntentional);
        let mut ids: BTreeMap<_, _> = self.blocks.drain(..).map(|b| (b.part, b.id)).collect();
        self.shown.clear();
        self.view = Rect::ZERO;
        let gutter = (0..24)
            .map(|h| font::measure_text(&f.hour(h), t.type_scale.label, FontWeight::Medium).width)
            .fold(
                font::measure_text("All day", t.type_scale.label, FontWeight::Medium).width,
                f32::max,
            )
            + s.s4;
        self.head = ctx.control_height() + gap;
        if r.width < gutter + min || r.height < self.head + min * 2. + gap || self.days.is_empty() {
            return root;
        }
        let single = ctx.compact || (r.width - gutter) / (self.days.len() as f32) < s.s8 * 3.;
        if single {
            self.shown.push(self.cursor.date)
        } else {
            self.shown.clone_from(&self.days)
        }
        self.col = (r.width - gutter) / self.shown.len() as f32;
        let most = self
            .shown
            .iter()
            .filter_map(|d| self.bands.get(d))
            .map(Vec::len)
            .max()
            .unwrap_or(0);
        let max_rows = if ctx.compact { 2 } else { 4 };
        let rows = most
            .clamp(1, max_rows)
            .min(((r.height - self.head - min) / (min + gap)) as usize);
        let top = r.y + self.head + rows as f32 * (min + gap);
        self.view = Rect::new(r.x + gutter, top, r.width - gutter, r.bottom() - top);
        if self.initial {
            let first = self
                .shown
                .iter()
                .filter_map(|d| self.lanes.get(d)?.first())
                .map(|lane| self.rows[lane.index].start())
                .min();
            let now = self
                .now
                .filter(|n| self.shown.contains(&n.date))
                .map(|n| n.minute);
            let minute = first.into_iter().chain(now).min().unwrap_or(540);
            self.scroll = f32::from(minute.saturating_sub(60));
            self.cursor.minute = minute / self.step * self.step;
            self.initial = false;
        }
        self.clamp_scroll();
        if self.y(self.cursor.minute) < top || self.y(self.cursor.minute) >= r.bottom() {
            self.cursor.minute =
                ((self.scroll / self.step as f32).ceil() as u16 * self.step).min(1439);
        }
        self.skip_gap(false);
        for (i, &day) in self.shown.iter().enumerate() {
            if let Some(rect) = self.gap_rect(day) {
                let gap = &self.gaps[&day];
                let name = format!(
                    "Clock change · {} · {} unavailable",
                    f.full_date(day),
                    f.time_range(gap.start, gap.end)
                );
                root.children.push(
                    LayoutNode::new(self.id.derived(i as u32), &name, WidgetRole::Text, rect)
                        .with_semantics(Semantics::new(AccessRole::StaticText).named(name))
                        .with_contrast(t.palette.text, t.palette.surface_sunken, false),
                );
            }
        }
        // One movable assistive target avoids a tab stop for every minute of a week.
        if let Some(x) = self.x(self.cursor.date) {
            let height = (self.hour * f32::from(self.step) / 60.)
                .max(min)
                .min(self.view.height);
            let y = self
                .y(self.cursor.minute)
                .clamp(top, (r.bottom() - height).max(top));
            let name = format!(
                "New event · {} · {}",
                f.full_date(self.cursor.date),
                f.minutes(self.cursor.minute)
            );
            let bounds = Rect::new(x, y, self.col, height);
            use crate::AccessActionKind::{Decrement, Focus, Increment, Press};
            root.children.push(
                LayoutNode::new(self.slot_id, &name, WidgetRole::Control, bounds).with_semantics(
                    Semantics::new(AccessRole::Button)
                        .named(name)
                        .described("Adjust the time or press to create a draft")
                        .with_actions(&[Focus, Press, Increment, Decrement]),
                ),
            );
        }
        let mut blocks = Vec::new();
        let mut add = |part: Part, rect: Rect, hit: Rect| {
            let id = ids.remove(&part).unwrap_or_else(WidgetId::next);
            let name = self.name(part);
            root.children.push(
                LayoutNode::new(id, &name, WidgetRole::Control, hit)
                    .with_semantics(Semantics::new(AccessRole::Button).named(name))
                    .with_contrast(t.palette.text, t.palette.surface, false),
            );
            blocks.push(Block {
                part,
                rect,
                hit,
                id,
            });
        };
        for (i, &day) in self.shown.iter().enumerate() {
            let x = self.view.x + self.col * i as f32;
            let mut heading = Rect::new(x, r.y, self.col, ctx.control_height());
            if single && self.days.len() > 1 && r.width > 3. * min + 2. * gap {
                heading = Rect {
                    x: r.x + min + gap,
                    width: r.width - 2. * (min + gap),
                    ..heading
                };
                for (n, x) in [(-1, r.x), (1, r.right() - min)] {
                    if day != self.neighbor(n) {
                        let rect = Rect::new(x, r.y, min, ctx.control_height());
                        add(Part::Turn(n), rect, rect)
                    }
                }
            }
            add(Part::Agenda(day), heading, heading);
            let bands = self.bands.get(&day).map_or(&[][..], Vec::as_slice);
            for (j, &index) in bands.iter().take(rows).enumerate() {
                let part = if j + 1 == rows && bands.len() > rows {
                    Part::More(day)
                } else {
                    Part::Item(index)
                };
                let rect = Rect::new(
                    x + gap / 2.,
                    r.y + self.head + (min + gap) * j as f32,
                    self.col - gap,
                    min,
                );
                add(part, rect, rect)
            }
            let Some(lanes) = self.lanes.get(&day) else {
                continue;
            };
            // If a cluster is too dense to hit, expose its agenda instead.
            let mut dense_until = 0.;
            for lane in lanes {
                let row = &self.rows[lane.index];
                let unit = self.col / lane.count as f32;
                let y = self.y(row.start());
                let end = self.y(row.end());
                if end <= top || y >= r.bottom() {
                    continue;
                }
                let dense = unit < min + gap;
                if dense && y < dense_until {
                    dense_until = dense_until.max(end);
                    continue;
                }
                let (part, left, width) = if dense {
                    dense_until = end;
                    (Part::More(day), x, self.col)
                } else {
                    (
                        Part::Item(lane.index),
                        x + unit * lane.col as f32,
                        unit * lane.span as f32,
                    )
                };
                let visual = (end - y - t.border_width()).max(t.control_heights.xs - s.s0_5);
                let base = Rect::new(left + gap / 2., y, width - gap, visual);
                let Some(rect) = base.intersection(&self.view) else {
                    continue;
                };
                let height = rect.height.max(min);
                let hit = Rect {
                    y: (rect.center().y - height / 2.).clamp(top, (r.bottom() - height).max(top)),
                    height,
                    ..rect
                };
                add(part, rect, hit);
            }
        }
        self.blocks = blocks;
        if !self.blocks.iter().any(|b| self.active == Some(b.part)) {
            self.active = None
        }
        root
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.bounds;
        let f = locale::current();
        c.fill_rect(r, p.surface);
        if self.shown.is_empty() {
            label(c, r, "No dates", t.type_scale.copy, p.muted, true);
            return;
        }
        let view = self.view;
        let gutter = Rect::new(r.x, r.y + self.head, view.x - r.x, ctx.control_height());
        label(c, gutter, "All day", t.type_scale.label, p.muted, true);
        c.push_clip(Rect::new(r.x, view.y, r.width, view.height));
        for i in 0..48 {
            let y = self.y(i * 30);
            if y < view.y || y > view.bottom() {
                continue;
            }
            let color = if i % 2 == 0 {
                p.border_subtle
            } else {
                p.surface.mix(p.border_subtle, 0.55)
            };
            c.fill_rect(Rect::new(view.x, y, view.width, t.border_width()), color);
            if i % 2 == 0 {
                let h = font::line_height(t.type_scale.label);
                label(
                    c,
                    Rect {
                        y: (y - h / 2.).max(view.y),
                        height: h,
                        ..gutter
                    },
                    &f.hour((i / 2) as u8),
                    t.type_scale.label,
                    p.muted,
                    true,
                )
            }
        }
        c.pop_clip();
        for i in 0..self.shown.len() {
            c.fill_rect(
                Rect::new(
                    view.x + self.col * i as f32,
                    r.y + self.head,
                    t.border_width(),
                    r.height - self.head,
                ),
                p.border_subtle,
            )
        }
        c.fill_rect(Rect::new(r.x, view.y, r.width, t.border_width()), p.border);
        for b in &self.blocks {
            let rect = b.rect;
            let hot = self.hover == Some(b.part)
                || self
                    .pressed
                    .as_ref()
                    .is_some_and(|a| *a == self.target(b.part));
            let corners = CornerRadii::all(t.radii.sm);
            if hot {
                c.fill_rounded_rect(rect, corners, p.hover)
            }
            match b.part {
                Part::Item(i) => {
                    let area = self.label_area(self.rows[i].date(), rect);
                    self.rows[i].chip(c, ctx, rect, Some(area), hot);
                    if self.rows[i].editable()
                        && self.y(self.rows[i].end()) <= view.bottom()
                        && (ctx.compact || hot || self.active == Some(b.part))
                        && rect.width >= s.s6
                    {
                        c.fill_rounded_rect(
                            Rect::new(rect.center().x - s.s2, rect.bottom() - s.s1, s.s4, s.s0_5),
                            corners,
                            p.text,
                        )
                    }
                }
                Part::More(_) => label(c, rect, "More events", t.type_scale.label, p.text, true),
                Part::Turn(n) => label(
                    c,
                    rect,
                    if n < 0 { "‹" } else { "›" },
                    t.type_scale.heading,
                    p.text,
                    true,
                ),
                Part::Agenda(d) => {
                    let today = self.now.is_some_and(|n| n.date == d);
                    let name = if self.shown.len() == 1 {
                        format!("{} · Agenda", f.weekday_month_day(d))
                    } else {
                        format!("{} {}", crate::civil::weekday_abbrev(d.weekday()), d.day)
                    };
                    line_label(
                        c,
                        rect,
                        &name,
                        t.type_scale.copy,
                        FontWeight::SemiBold,
                        if today { p.accent_ink } else { p.text },
                        true,
                    );
                    if today {
                        c.fill_rounded_rect(
                            Rect::new(rect.center().x - s.s4, rect.bottom() - s.s0_5, s.s8, s.s0_5),
                            corners,
                            p.accent_ink,
                        )
                    }
                }
            }
            if self.active == Some(b.part) && ctx.is_focus_visible(self.id) {
                c.draw_focus_ring(
                    b.hit.inset(Insets::all(s.s1)),
                    corners,
                    t.focus_width,
                    t.focus_offset,
                    p.focus,
                )
            }
        }
        if let Some((x, y)) = self
            .now
            .and_then(|now| Some((self.x(now.date)?, self.now_y()?)))
        {
            c.fill_rect(Rect::new(x, y, self.col, t.focus_width), p.accent_ink);
            c.fill_circle(Point::new(x, y), s.s1, p.accent_ink);
        }
        self.paint_preview(c, ctx);
        for &day in &self.shown {
            if let Some(rect) = self.gap_rect(day) {
                c.fill_rect(rect, p.surface_sunken);
                if rect.height >= font::line_height(t.type_scale.label) {
                    label(c, rect, "Clock change", t.type_scale.label, p.text, true);
                }
            }
        }
        // During a keyboard edit the proposal outline replaces the slot ring.
        if self.preview().is_none() && self.active.is_none() && ctx.is_focus_visible(self.id) {
            if let Some(x) = self.x(self.cursor.date) {
                let y = self.y(self.cursor.minute);
                let h = (self.hour * f32::from(self.step) / 60.)
                    .max(t.control_heights.xs)
                    .min(view.height);
                let area = Rect::new(
                    x,
                    y.clamp(view.y, (view.bottom() - h).max(view.y)),
                    self.col,
                    h,
                );
                c.draw_focus_ring(
                    area.inset(Insets::all(t.focus_width + t.focus_offset)),
                    CornerRadii::all(t.radii.xs),
                    t.focus_width,
                    t.focus_offset,
                    p.focus,
                )
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::Scroll { pos, delta_y, .. }
                if self.bounds.contains_half_open(pos) && delta_y.is_finite() && self.hour > 0. =>
            {
                let old = self.scroll;
                self.scroll += delta_y * 60. / self.hour;
                self.clamp_scroll();
                if old == self.scroll {
                    return EventResponse::IGNORED;
                }
                self.hover = None;
                self.cancel();
            }
            Event::LongPress { pos }
            | Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.cancel();
                self.pressed = self.hit(pos);
                if self.pressed.is_none() {
                    return EventResponse::IGNORED;
                }
                self.start_drag(pos, ctx);
                if let Some(GridHit::Slot(slot)) = self.pressed {
                    self.cursor = slot;
                    self.active = None
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos) => {
                // The touch host reports a stationary hold ending as a pointer exit.
                if self.origin.is_some() && pos.x < 0. && pos.y < 0. {
                    self.cancel();
                    return EventResponse::HANDLED_REPAINT;
                }
                self.drag(pos, ctx);
                let old = self.hover;
                self.hover = self.block(pos).map(|b| b.part);
                return EventResponse {
                    handled: self.dragging,
                    needs_repaint: self.dragging || old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let Some(hit) = self.pressed.take() else {
                    return EventResponse::IGNORED;
                };
                self.drag(pos, ctx);
                if self.dragging {
                    if self.slot(pos).is_some() {
                        self.commit()
                    } else {
                        self.cancel()
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
                if self.hit(pos) == Some(hit.clone()) {
                    if let Some(part) = self.block(pos).map(|b| b.part) {
                        self.activate(part)
                    } else {
                        self.action = Some(hit);
                        self.commit()
                    }
                }
                self.cancel();
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) && self.edit_key(key) => {}
            Event::KeyDown { key, modifiers, .. }
                if ctx.is_focused(self.id) && self.key(key, modifiers.shift) => {}
            Event::FocusLost => {
                self.cancel();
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
        if id == self.slot_id && !self.shown.is_empty() {
            self.active = None;
            match action {
                AccessAction::Focus => {}
                AccessAction::Press => {
                    self.key(Key::Enter, false);
                }
                AccessAction::Increment => {
                    self.key(Key::ArrowDown, false);
                }
                AccessAction::Decrement => {
                    self.key(Key::ArrowUp, false);
                }
                _ => return EventResponse::IGNORED,
            }
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        if let Some(part) = self.blocks.iter().find(|b| b.id == id).map(|b| b.part) {
            match action {
                AccessAction::Press => self.activate(part),
                AccessAction::Focus => self.active = Some(part),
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
