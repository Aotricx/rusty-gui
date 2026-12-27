//! Months to choose a span of days in.
use crate::widgets::{
    Control,
    icon::draw_icon,
    label, line_label,
    phone::{Leaf, turned},
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Key, LayoutNode, LivePoliteness, MouseButton, Point, Rect,
    Semantics, SimpleDate, Size, UiContext, Widget, WidgetId, WidgetRole, civil::days_from_civil,
    font, input::CursorIcon, locale,
};

/// Days from the first to the last, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    /// The first day.
    pub start: SimpleDate,
    /// The last day, never before the first.
    pub end: SimpleDate,
}
impl DateRange {
    /// The days between two dates given in any order.
    #[must_use]
    pub fn new(a: SimpleDate, b: SimpleDate) -> Self {
        Self {
            start: a.min(b),
            end: a.max(b),
        }
    }
    /// How many days it has, at least one.
    #[must_use]
    pub fn days(self) -> u32 {
        (count(self.end) - count(self.start) + 1).max(1) as u32
    }
    /// Whether `date` is one of its days.
    #[must_use]
    pub fn contains(self, date: SimpleDate) -> bool {
        self.start <= date && date <= self.end
    }
}
fn count(d: SimpleDate) -> i64 {
    days_from_civil(d.year, d.month, d.day)
}
fn first_of(d: SimpleDate) -> SimpleDate {
    SimpleDate { day: 1, ..d }
}

/// What the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    Before,
    After,
    Preset(usize),
    Day(SimpleDate),
}
#[derive(Debug, Clone, Copy, Default)]
struct Month {
    first: Option<SimpleDate>,
    title: Rect,
    weekdays: Rect,
    grid: Rect,
}

/// Chooses a first and a last day, in two months beside each other or one on a phone.
///
/// Press the two days one after the other in any order, or drag from one to the other. The days
/// that would be chosen are shown on the way. With the keyboard the arrow keys move by a day and
/// a week. Page Up/Down moves by a month, or by a year with Shift. Enter takes a day and Escape
/// takes the first one back. Weeks and names follow the region of the person.
///
/// ```
/// use rusty_gui::{DateRange, DateRangePicker, SimpleDate};
/// if let (Some(a), Some(b)) = (SimpleDate::new(2026, 5, 4), SimpleDate::new(2026, 5, 12)) {
///     let picker = DateRangePicker::new().with_range(DateRange::new(b, a));
///     assert_eq!(picker.range().map(DateRange::days), Some(9));
/// }
/// ```
#[derive(Debug)]
pub struct DateRangePicker {
    control: Control,
    range: Option<DateRange>,
    /// The first of the two days, while the second one is missing.
    open: Option<SimpleDate>,
    today: SimpleDate,
    cursor: SimpleDate,
    /// The first month that is shown.
    month: SimpleDate,
    limits: [Option<SimpleDate>; 2],
    presets: Vec<(String, DateRange)>,
    label: String,
    hover: Option<Spot>,
    pressed: Option<Spot>,
    changed: bool,
    months: [Month; 2],
    arrows: [Rect; 2],
    places: Vec<Rect>,
    foot: Rect,
    leaf: Leaf,
}
impl Default for DateRangePicker {
    fn default() -> Self {
        Self::new()
    }
}
impl DateRangePicker {
    /// Shows the present month with nothing chosen.
    #[must_use]
    pub fn new() -> Self {
        let today = SimpleDate::today();
        Self {
            control: Control::new(),
            range: None,
            open: None,
            today,
            cursor: today,
            month: first_of(today),
            limits: [None, None],
            presets: Vec::new(),
            label: "Dates".into(),
            hover: None,
            pressed: None,
            changed: false,
            months: Default::default(),
            arrows: [Rect::ZERO; 2],
            places: Vec::new(),
            foot: Rect::ZERO,
            leaf: Leaf::default(),
        }
    }
    /// The day that is marked as today, when the clock of the device is not the one that counts.
    #[must_use]
    pub fn with_today(mut self, today: SimpleDate) -> Self {
        self.today = today;
        if self.range.is_none() {
            self.cursor = today;
            self.month = first_of(today);
        }
        self
    }
    /// Chooses a span and shows its first month.
    #[must_use]
    pub fn with_range(mut self, range: DateRange) -> Self {
        self.set_range(Some(range));
        self
    }
    /// The first and the last day that can be chosen.
    #[must_use]
    pub fn with_limits(mut self, first: Option<SimpleDate>, last: Option<SimpleDate>) -> Self {
        self.limits = [first, last];
        self
    }
    /// Spans to take with one press, such as "Last 7 days".
    #[must_use]
    pub fn with_presets(
        mut self,
        presets: impl IntoIterator<Item = (impl Into<String>, DateRange)>,
    ) -> Self {
        self.presets = presets.into_iter().map(|(n, r)| (n.into(), r)).collect();
        self
    }
    /// What the days are for, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// The chosen span. While only one of the two days is chosen it is still the one before.
    #[must_use]
    pub fn range(&self) -> Option<DateRange> {
        self.range
    }
    /// Chooses a span, or nothing.
    pub fn set_range(&mut self, range: Option<DateRange>) {
        self.range = range;
        self.open = None;
        if let Some(range) = range {
            self.cursor = range.start;
            self.month = first_of(range.start);
        }
    }
    /// Whether the person chose another span since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    fn allowed(&self, d: SimpleDate) -> bool {
        self.limits[0].is_none_or(|f| d >= f) && self.limits[1].is_none_or(|l| d <= l)
    }
    fn preset(&self, i: usize) -> Option<DateRange> {
        let range = self.presets.get(i)?.1;
        (self.allowed(range.start) && self.allowed(range.end)).then_some(range)
    }
    fn choose(&mut self, range: DateRange) {
        self.changed |= self.range != Some(range);
        self.range = Some(range);
        self.open = None;
    }
    /// A press on a day: the first one, or the second.
    fn take(&mut self, day: SimpleDate) {
        if !self.allowed(day) {
            return;
        }
        self.cursor = day;
        match self.open {
            Some(first) => self.choose(DateRange::new(first, day)),
            None => self.open = Some(day),
        }
    }
    /// The span to draw: the chosen one, or the one that is about to be.
    fn shown(&self) -> Option<DateRange> {
        let Some(first) = self.open else {
            return self.range;
        };
        let to = match self.hover {
            Some(Spot::Day(day)) if self.allowed(day) => day,
            _ => self.cursor,
        };
        Some(DateRange::new(first, to))
    }
    fn cell(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
    }
    fn wide(ctx: &UiContext<'_>) -> f32 {
        Self::cell(ctx) * 7.
    }
    fn columns(width: f32, ctx: &UiContext<'_>) -> usize {
        if width >= Self::wide(ctx) * 2. + ctx.theme.spacing.s6 {
            2
        } else {
            1
        }
    }
    fn small(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.type_scale.copy
        } else {
            ctx.theme.type_scale.label
        }
    }
    /// Places the presets in rows and returns the height they need, with the room below.
    fn flow(&self, r: Rect, ctx: &UiContext<'_>, mut put: impl FnMut(Rect)) -> f32 {
        if self.presets.is_empty() {
            return 0.;
        }
        let s = ctx.theme.spacing;
        let high = if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.sm
        };
        let gap = if ctx.compact { s.touch_gap } else { s.s1_5 };
        let (mut x, mut y) = (r.x, r.y);
        for (name, _) in &self.presets {
            let text = font::measure_text(name, Self::small(ctx), FontWeight::Medium).width;
            let wide = (text.ceil() + s.s3 * 2.).min(r.width);
            if x + wide > r.right() + 0.5 && x > r.x {
                (x, y) = (r.x, y + high + gap);
            }
            put(Rect::new(x, y, wide, high));
            x += wide + gap;
        }
        y + high + s.s3 - r.y
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let cell = Self::cell(ctx).min(r.width / 7.);
        let wide = cell * 7.;
        let columns = Self::columns(r.width, ctx);
        let line = font::line_height(Self::small(ctx)) + s.s1;
        let all = wide * columns as f32 + s.s6 * (columns - 1) as f32;
        let left = r.x + ((r.width - all) * 0.5).max(0.);
        let mut places = Vec::with_capacity(self.presets.len());
        let row = Rect::new(left, r.y, all, 0.);
        let top = r.y + self.flow(row, ctx, |p| places.push(p));
        self.places = places;
        self.months = Default::default();
        // A month without a day to choose is of no use beside one that has some.
        if let Some(last) = self.limits[1] {
            self.month = self
                .month
                .min(first_of(last).add_months(1 - columns as i32));
        }
        if let Some(first) = self.limits[0] {
            self.month = self.month.max(first_of(first));
        }
        for i in 0..columns {
            let x = left + i as f32 * (wide + s.s6);
            self.months[i] = Month {
                first: Some(self.month.add_months(i as i32)),
                title: Rect::new(x, top, wide, cell),
                weekdays: Rect::new(x, top + cell, wide, line),
                grid: Rect::new(x, top + cell + line, wide, cell * 6.),
            };
        }
        let right = left + all;
        self.arrows = [
            Rect::new(left, top, cell, cell),
            Rect::new(right - cell, top, cell, cell),
        ];
        let y = top + cell * 7. + line + s.s2;
        self.foot = Rect::new(left, y, all, font::line_height(t.type_scale.copy));
    }
    /// Column and row of a day in its month.
    fn slot(date: SimpleDate, week: &locale::Formats) -> (usize, usize) {
        let before = usize::from(week.week_column(first_of(date).weekday()));
        let at = before + usize::from(date.day) - 1;
        (at % 7, at / 7)
    }
    fn place(month: &Month, date: SimpleDate, week: &locale::Formats) -> Rect {
        let (column, row) = Self::slot(date, week);
        let d = month.grid.width / 7.;
        Rect::new(
            month.grid.x + column as f32 * d,
            month.grid.y + row as f32 * d,
            d,
            d,
        )
    }
    /// Whether there is a day to choose in the months before and after the ones that are shown.
    fn turns(&self) -> [bool; 2] {
        let last = self.months.iter().filter_map(|m| m.first).max();
        let last = last.unwrap_or(self.month);
        [
            self.limits[0].is_none_or(|first| first < self.month),
            self.limits[1].is_none_or(|day| first_of(day) > last),
        ]
    }
    fn hit(&self, p: Point) -> Option<Spot> {
        if let Some(i) = self.places.iter().position(|r| r.contains_half_open(p)) {
            return self.preset(i).map(|_| Spot::Preset(i));
        }
        for (r, spot) in self.arrows.iter().zip([Spot::Before, Spot::After]) {
            if r.contains_half_open(p) {
                let [before, after] = self.turns();
                let on = if spot == Spot::Before { before } else { after };
                return on.then_some(spot);
            }
        }
        let week = locale::current();
        for month in &self.months {
            let Some(first) = month.first else { continue };
            if month.grid.contains_half_open(p) {
                let d = month.grid.width / 7.;
                let column = ((p.x - month.grid.x) / d) as usize;
                let row = ((p.y - month.grid.y) / d) as usize;
                let before = usize::from(week.week_column(first.weekday()));
                let day = (row * 7 + column + 1).checked_sub(before)?;
                return u8::try_from(day)
                    .ok()
                    .and_then(|day| SimpleDate::new(first.year, first.month, day))
                    .map(Spot::Day);
            }
        }
        None
    }
    fn act(&mut self, spot: Spot) {
        match spot {
            Spot::Before if self.turns()[0] => self.month = self.month.add_months(-1),
            Spot::After if self.turns()[1] => self.month = self.month.add_months(1),
            Spot::Before | Spot::After => {}
            Spot::Preset(i) => {
                if let Some(range) = self.preset(i) {
                    self.choose(range);
                    self.cursor = range.end;
                    self.reveal(range.end);
                    self.reveal(range.start);
                }
            }
            Spot::Day(day) => self.take(day),
        }
    }
    /// Turns the pages so far that the day can be seen.
    fn reveal(&mut self, day: SimpleDate) {
        let shown = self.months.iter().filter(|m| m.first.is_some()).count();
        let last = self.month.add_months(shown.max(1) as i32 - 1);
        if first_of(day) < self.month {
            self.month = first_of(day);
        } else if first_of(day) > last {
            self.month = first_of(day).add_months(1 - shown.max(1) as i32);
        }
    }
    fn text(&self) -> String {
        let formats = locale::current();
        if let Some(first) = self.open {
            return match self.hover {
                Some(Spot::Day(day)) if day != first && self.allowed(day) => {
                    Self::write(DateRange::new(first, day), &formats)
                }
                _ => format!("{}, now the other day", formats.date(first)),
            };
        }
        match self.range {
            Some(range) => Self::write(range, &formats),
            None => "Choose the first day".into(),
        }
    }
    fn write(range: DateRange, formats: &locale::Formats) -> String {
        let days = range.days();
        let unit = if days == 1 { "day" } else { "days" };
        if days == 1 {
            format!("{}, 1 day", formats.date(range.start))
        } else {
            let (a, b) = (formats.date(range.start), formats.date(range.end));
            format!("{a} \u{2013} {b}, {days} {unit}")
        }
    }
    fn day_id(&self, day: SimpleDate) -> WidgetId {
        self.control
            .id
            .derived(100 + count(day).rem_euclid(1 << 24) as u32)
    }
}
impl Widget for DateRangePicker {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let s = t.spacing;
        let two = Self::wide(ctx) * 2. + s.s6;
        let wide = if c.max_width >= two {
            two
        } else {
            Self::wide(ctx)
        };
        let wide = wide.min(c.max_width);
        let presets = self.flow(Rect::new(0., 0., wide, 0.), ctx, |_| {});
        let cell = Self::cell(ctx).min(wide / 7.);
        let words = font::line_height(Self::small(ctx)) + s.s1;
        let foot = s.s2 + font::line_height(t.type_scale.copy);
        c.constrain(Size::new(wide, presets + cell * 7. + words + foot))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let formats = locale::current();
        let button = |id: WidgetId, name: String, place: Rect| {
            LayoutNode::new(id, name.clone(), WidgetRole::Text, place).with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(name)
                    .with_actions(&[AccessActionKind::Press]),
            )
        };
        let id = self.control.id;
        let mut nodes = vec![
            button(id.derived(1), "Previous month".into(), self.arrows[0]),
            button(id.derived(2), "Next month".into(), self.arrows[1]),
        ];
        for (node, on) in nodes.iter_mut().zip(self.turns()) {
            node.semantics = node.semantics.take().map(|s| s.disabled(!on));
        }
        for (i, (name, _)) in self.presets.iter().enumerate() {
            let mut node = button(id.derived(10 + i as u32), name.clone(), self.places[i]);
            node.semantics = node.semantics.map(|s| s.disabled(self.preset(i).is_none()));
            nodes.push(node);
        }
        let shown = self.shown();
        for month in &self.months {
            let Some(first) = month.first else { continue };
            for day in 1..=SimpleDate::days_in_month(first.year, first.month) {
                let date = SimpleDate { day, ..first };
                let place = Self::place(month, date, &formats);
                let mut node = button(self.day_id(date), formats.full_date(date), place);
                if let Some(semantics) = node.semantics.take() {
                    let inside = shown.is_some_and(|r| r.contains(date));
                    node.semantics = Some(semantics.selected(inside).disabled(!self.allowed(date)));
                }
                nodes.push(node);
            }
        }
        let text = self.text();
        nodes.push(
            LayoutNode::new(id.derived(3), "DateRangeText", WidgetRole::Text, self.foot)
                .with_contrast(p.text, p.surface, false)
                .with_semantics(
                    Semantics::new(AccessRole::Status)
                        .named(&text)
                        .live(LivePoliteness::Polite),
                ),
        );
        LayoutNode::new(id, "DateRangePicker", WidgetRole::Control, r)
            .with_interactive(true)
            .with_semantics(
                Semantics::new(AccessRole::Table)
                    .named(&self.label)
                    .with_text_value(format!("{}. {text}", formats.full_date(self.cursor))),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.control.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let formats = locale::current();
        let round = CornerRadii::all(t.radii.control());
        let fill = |spot: Spot| {
            if self.pressed == Some(spot) && self.hover == Some(spot) {
                Some(p.press)
            } else {
                (self.hover == Some(spot)).then_some(p.hover)
            }
        };
        let small = Self::small(ctx);
        for (i, ((name, range), place)) in self.presets.iter().zip(&self.places).enumerate() {
            let enabled = self.preset(i).is_some();
            let chosen = enabled && self.open.is_none() && self.range == Some(*range);
            let ground = if !enabled {
                p.surface_sunken
            } else if chosen {
                p.selected
            } else {
                p.surface_control
            };
            c.fill_rounded_rect(*place, round, fill(Spot::Preset(i)).unwrap_or(ground));
            let (wide, edge) = if chosen {
                (t.focus_width, p.accent)
            } else {
                (t.border_width(), p.border)
            };
            c.stroke_rounded_rect(*place, round, wide, edge);
            let ink = if enabled { p.text } else { p.muted };
            label(c, *place, name, small, ink, true);
        }
        let [before, after] = self.turns();
        for (place, spot, icon, on) in [
            (self.arrows[0], Spot::Before, IconName::ChevronLeft, before),
            (self.arrows[1], Spot::After, IconName::ChevronRight, after),
        ] {
            if let Some(fill) = fill(spot) {
                c.fill_rounded_rect(place, round, fill);
            }
            let at = place.center();
            let icon_place = Rect::new(at.x - s.s2, at.y - s.s2, s.s4, s.s4);
            let ink = if on { p.text } else { p.border_strong };
            draw_icon(c, icon_place, icon, t.focus_width, ink);
        }
        let shown = self.shown();
        let copy = t.type_scale.copy;
        for month in &self.months {
            let Some(first) = month.first else { continue };
            let title = formats.month_year(first);
            let weight = FontWeight::SemiBold;
            let d = month.grid.width / 7.;
            // Leave the two outside columns free for the month arrows.
            let size =
                if font::measure_text(&title, copy, weight).width > month.title.width - 2. * d {
                    t.type_scale.label
                } else {
                    copy
                };
            line_label(c, month.title, &title, size, weight, p.text, true);
            let weekday_size = if d < Self::cell(ctx) {
                t.type_scale.label
            } else {
                small
            };
            for (i, day) in formats.week().into_iter().enumerate() {
                // The third of May 2026 is a Sunday.
                let sample = SimpleDate {
                    year: 2026,
                    month: 5,
                    day: 3 + day,
                };
                let name = formats.weekday_month_day(sample);
                let mut name: String = name.chars().take_while(|c| c.is_alphabetic()).collect();
                if let Some((cut, _)) = name.char_indices().nth(2) {
                    name.truncate(cut);
                }
                let w = month.weekdays;
                let place = Rect::new(w.x + i as f32 * d, w.y, d, w.height);
                label(c, place, &name, weekday_size, p.muted, true);
            }
            let last = SimpleDate {
                day: SimpleDate::days_in_month(first.year, first.month),
                ..first
            };
            let pad = 1.5;
            let circle = CornerRadii::all(t.radii.md.min(d * 0.5));
            // The band below the days, a piece for every week.
            if let Some(range) = shown {
                let (from, to) = (range.start.max(first), range.end.min(last));
                let mut day = from;
                while from <= to && day <= to {
                    let start = Self::place(month, day, &formats);
                    let (column, _) = Self::slot(day, &formats);
                    let left = (6 - column) as i32;
                    let end = day.add_days(left).min(to);
                    let stop = Self::place(month, end, &formats);
                    let mut band =
                        Rect::new(start.x, start.y + pad, stop.right() - start.x, d - pad * 2.);
                    let mut round = CornerRadii::ZERO;
                    let r = circle.top_left;
                    if day == range.start || column == 0 || day.day == 1 {
                        (round.top_left, round.bottom_left) = (r, r);
                        band.x += pad;
                        band.width -= pad;
                    }
                    if end == range.end || end == last || Self::slot(end, &formats).0 == 6 {
                        (round.top_right, round.bottom_right) = (r, r);
                        band.width -= pad;
                    }
                    c.fill_rounded_rect(band, round, p.accent_soft);
                    if end >= to {
                        break;
                    }
                    day = end.add_days(1);
                }
            }
            for day in 1..=last.day {
                let date = SimpleDate { day, ..first };
                let place = Self::place(month, date, &formats);
                let inner = place.inset(crate::Insets::all(pad));
                let can = self.allowed(date);
                let is_end = shown.is_some_and(|r| r.start == date || r.end == date);
                let inside = shown.is_some_and(|r| r.contains(date));
                let first_only = self.open.is_none_or(|open| open == date);
                let mut ink = if !can {
                    p.border_strong
                } else if inside {
                    crate::widgets::agent::kit::ink_on(p.accent_soft, t)
                } else {
                    p.text
                };
                if is_end && first_only {
                    c.fill_rounded_rect(inner, circle, p.accent);
                    ink = p.accent_text;
                } else if is_end {
                    // Not taken yet.
                    c.stroke_rounded_rect(inner, circle, t.focus_width, p.accent);
                } else if can {
                    if let Some(fill) = fill(Spot::Day(date)) {
                        c.fill_rounded_rect(inner, circle, fill);
                        ink = p.text;
                    }
                }
                let mut buffer = [0; 2];
                let text = two_digits(day, &mut buffer);
                let weight = if is_end || date == self.today {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                };
                line_label(c, inner, text, copy, weight, ink, true);
                if !can {
                    let (y, half) = (inner.center().y, s.s2);
                    let x = inner.center().x;
                    let (a, b) = (Point::new(x - half, y), Point::new(x + half, y));
                    c.draw_line(a, b, t.border_width(), p.border_strong);
                }
                if date == self.today {
                    let dot = Point::new(inner.center().x, inner.bottom() - s.s1);
                    c.fill_circle(dot, 1.5, ink);
                }
                if ctx.is_focus_visible(self.control.id) && date == self.cursor {
                    let (wide, off) = (t.focus_width, t.focus_offset * 0.5);
                    c.draw_focus_ring(inner, circle, wide, off, p.focus);
                }
            }
        }
        let ink = if self.range.is_some() || self.open.is_some() {
            p.text
        } else {
            p.muted
        };
        label(c, self.foot, &self.text(), copy, ink, true);
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(action, AccessAction::Press) {
            let id = self.control.id;
            let days = self
                .months
                .iter()
                .filter_map(|m| m.first)
                .flat_map(|first| {
                    (1..=SimpleDate::days_in_month(first.year, first.month))
                        .map(move |day| SimpleDate { day, ..first })
                });
            let spots = [(id.derived(1), Spot::Before), (id.derived(2), Spot::After)];
            let presets =
                (0..self.presets.len()).map(|i| (id.derived(10 + i as u32), Spot::Preset(i)));
            let found = (spots.into_iter().chain(presets))
                .chain(days.map(|d| (self.day_id(d), Spot::Day(d))))
                .find(|(id, _)| *id == target);
            if let Some((_, spot)) = found {
                self.act(spot);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let days = Rect::new(
            self.control.bounds.x,
            self.months[0].weekdays.y,
            self.control.bounds.width,
            self.months[0].grid.bottom() - self.months[0].weekdays.y,
        );
        if let Some(by) = self.leaf.swipe(e, days) {
            let [before, after] = self.turns();
            match by {
                1 if after => self.act(Spot::After),
                -1 if before => self.act(Spot::Before),
                _ => {}
            }
            return turned(by);
        }
        match e {
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(*pos);
                if let (Some(Spot::Day(from)), Some(Spot::Day(to))) = (self.pressed, self.hover) {
                    if from != to && self.open.is_none() && self.allowed(from) {
                        // The press became a drag.
                        self.open = Some(from);
                        self.cursor = from;
                    }
                }
                let can = !matches!(self.hover, Some(Spot::Day(d)) if !self.allowed(d));
                EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: self.hover.filter(|_| can).map(|_| CursorIcon::Pointer),
                    handled: self.pressed.is_some(),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(*pos);
                self.hover = self.pressed;
                if self.pressed.is_none() {
                    let focused = ctx.is_focused(self.control.id);
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let Some(pressed) = self.pressed.take() else {
                    return EventResponse::IGNORED;
                };
                let on = self.hit(*pos);
                match (pressed, on) {
                    (_, Some(on)) if on == pressed => self.act(on),
                    (Spot::Day(from), Some(Spot::Day(to)))
                        if self.open == Some(from) && self.allowed(to) =>
                    {
                        self.take(to);
                    }
                    _ => {}
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::FocusLost => {
                (self.hover, self.pressed) = (None, None);
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.control.id) => {
                let months = if modifiers.shift { 12 } else { 1 };
                let day = self.cursor;
                let column = i32::from(locale::current().week_column(day.weekday()));
                let to = match key {
                    Key::ArrowLeft => day.add_days(-1),
                    Key::ArrowRight => day.add_days(1),
                    Key::ArrowUp => day.add_days(-7),
                    Key::ArrowDown => day.add_days(7),
                    Key::Home => day.add_days(-column),
                    Key::End => day.add_days(6 - column),
                    Key::PageUp => day.add_months(-months),
                    Key::PageDown => day.add_months(months),
                    Key::Enter | Key::Character(' ') => {
                        self.take(day);
                        day
                    }
                    Key::Escape if self.open.is_some() => {
                        self.open = None;
                        day
                    }
                    _ => return EventResponse::IGNORED,
                };
                let [low, high] = self.limits;
                let to = low.map_or(to, |low| to.max(low));
                self.cursor = high.map_or(to, |high| to.min(high));
                self.reveal(self.cursor);
                self.hover = None;
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}
fn two_digits(n: u8, buffer: &mut [u8; 2]) -> &str {
    *buffer = [b'0' + n / 10 % 10, b'0' + n % 10];
    let from = usize::from(n < 10);
    std::str::from_utf8(&buffer[from..]).unwrap_or_default()
}
