use super::*;
use crate::widgets::agent::common::{para_height, text_width};
use crate::{
    AccessAction, Canvas, Constraints, DatePicker, IconName, LayerStack, LayoutNode, PickList,
    Router, SegmentOption, SegmentedControl, SimpleDate, Size, Widget, WidgetId, WidgetRole,
    civil::WEEKDAY_NAMES, input::RouteItem, locale,
};
use std::{cell::RefCell, rc::Rc};

const UNITS: [&str; 5] = ["Never", "Daily", "Weekly", "Monthly", "Yearly"];
const UNITS_TYPED: [Frequency; 5] = [
    Frequency::Never,
    Frequency::Daily,
    Frequency::Weekly,
    Frequency::Monthly,
    Frequency::Yearly,
];
fn segments(index: usize) -> SegmentedControl {
    SegmentedControl::new(UNITS.map(|s| SegmentOption::new(s, s)).into())
        .with_label("Frequency")
        .with_selected(UNITS[index])
}
fn month_names(start: SimpleDate) -> [String; 2] {
    let day = start.day;
    let suffix = match day {
        1 | 21 | 31 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    };
    let nth = ["first", "second", "third", "fourth", "fifth"]
        [usize::from(day.saturating_sub(1).min(30) / 7)];
    [
        format!("On the {day}{suffix}"),
        format!("On the {nth} {}", WEEKDAY_NAMES[start.weekday() as usize]),
    ]
}
fn unit(f: Frequency) -> usize {
    UNITS_TYPED.iter().position(|v| *v == f).unwrap_or(3)
}

struct Week {
    shell: Shell,
    days: [bool; 7],
}
impl Week {
    fn columns(w: f32, ctx: &UiContext<'_>) -> usize {
        let gap = ctx.theme.spacing.touch_gap;
        let capacity = (((w + gap) / (ctx.control_height() + gap)) as usize).clamp(1, 7);
        7usize.div_ceil(7usize.div_ceil(capacity))
    }
}
impl Model for Week {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "Repeat days"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Weekdays")
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        // Abbreviations need less width than a scaled square button.
        let target = if ctx.compact {
            crate::ControlHeights::default()
                .touch
                .max(text_width("We", metrics(ctx).label) + ctx.theme.spacing.s1)
        } else {
            ctx.control_height()
        };
        7. * target + 6. * ctx.theme.spacing.touch_gap
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let mut d = Doc::new();
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let gap = s.touch_gap;
        let columns = Self::columns(w, ctx);
        let pitch = (w + gap) / columns as f32;
        for (i, day) in locale::current().week().into_iter().enumerate() {
            let name = WEEKDAY_NAMES[day as usize];
            let key = (day + 6) % 7;
            let on = self.days[key as usize];
            let r = Rect::new(
                o.x + (i % columns) as f32 * pitch,
                o.y + (i / columns) as f32 * (ctx.control_height() + gap),
                pitch - gap,
                ctx.control_height(),
            );
            d.stop(
                Stop::new(key as u64, r, name)
                    .chrome(Chrome::Row)
                    .arrow()
                    .semantics(Semantics::new(AccessRole::Checkbox).checked(on))
                    .disabled(on && self.days.iter().filter(|v| **v).count() == 1),
            );
            if on {
                d.rect(
                    Rect::new(
                        r.center().x - s.s2,
                        r.bottom()
                            - if t.type_scale.copy_lg > t.spacing.s6 {
                                s.s3
                            } else {
                                s.s1
                            },
                        s.s4,
                        s.s0_5,
                    ),
                    t.radii.pill,
                    Some(p.accent_ink),
                    None,
                );
            }
            let short = &name[..if ctx.compact { 2 } else { 3 }];
            let size = if ctx.compact && text_width("We", metrics(ctx).copy) > r.width {
                metrics(ctx).label
            } else {
                metrics(ctx).copy
            };
            d.text_center(r, short, size, if on { p.accent_ink } else { p.muted });
        }
        d.height = 7usize.div_ceil(columns) as f32 * (ctx.control_height() + gap) - gap;
        d
    }
    fn activate(&mut self, k: u64, _: &UiContext<'_>) -> EventResponse {
        let v = &mut self.days[k as usize];
        *v = !*v;
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(Week);

struct Details {
    shell: Shell,
    start: SimpleDate,
    f: Frequency,
    every: u32,
}
fn counter(n: u32, frequency: Option<Frequency>, d: &mut Doc, r: Rect, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    let p = &t.palette;
    let s = t.spacing;
    let m = metrics(ctx);
    let count = frequency.is_none();
    let key = if count { 10 } else { 0 };
    let side = m.row;
    let before = if count { "After" } else { "Every" };
    let unit = frequency.map_or("time", |f| ["", "day", "week", "month", "year"][unit(f)]);
    let after = format!("{unit}{}", if n == 1 { "" } else { "s" });
    let value = n.to_string();
    let middle = (text_width(&value, m.copy) + s.s2)
        .max(side)
        .max(text_width(&after, m.label))
        .min((r.width - side * 2. - s.touch_gap * 2.).max(0.));
    let width = middle + 2. * (side + s.touch_gap);
    let x = r.center().x - width * 0.5;
    for (i, icon) in [IconName::Minus, IconName::Plus].into_iter().enumerate() {
        let box_r = Rect::new(x + i as f32 * (width - side), r.y, side, side);
        let label = format!(
            "{} {}",
            if i == 0 { "Decrease" } else { "Increase" },
            if count { "count" } else { "interval" }
        );
        d.rect(box_r, t.radii.control(), Some(p.surface_sunken), None);
        d.stop(
            Stop::new(key + i as u64, box_r, label)
                .chrome(Chrome::Icon(icon))
                .disabled(if i == 0 { n == 1 } else { n == u32::MAX }),
        );
    }
    let space = (x - r.x - s.s2).max(0.);
    let box_x = x + side + s.touch_gap;
    if space < text_width(before, m.copy).max(text_width(&after, m.copy)) {
        let mid = r.center().x;
        let top = crate::font::line_height(m.copy);
        let label_h = crate::font::line_height(m.label);
        let at = r.center().y - (top + label_h) * 0.5;
        d.text_center(Rect::new(box_x, at, middle, top), &value, m.copy, p.text);
        d.text_center(
            Rect::new(
                mid - (middle + s.touch_gap) * 0.5,
                at + top,
                middle + s.touch_gap,
                label_h,
            ),
            &after,
            m.label,
            p.muted,
        );
    } else {
        d.text_center(Rect::new(box_x, r.y, middle, side), &value, m.copy, p.text);
        let label_w = text_width(before, m.copy) + s.s0_5;
        d.text(
            Rect::new(x - s.s2 - label_w, r.y, label_w, side),
            before,
            m.copy,
            p.text,
        );
        d.text(
            Rect::new(x + width + s.s2, r.y, space, side),
            &after,
            m.copy,
            p.text,
        );
    }
}
impl Model for Details {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "Repeat details"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Interval and end")
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let mut d = Doc::new();
        let m = metrics(ctx);
        let s = ctx.theme.spacing;
        let p = &ctx.theme.palette;
        let mut y = o.y;
        counter(
            self.every,
            Some(self.f),
            &mut d,
            Rect::new(o.x, y, w, m.row),
            ctx,
        );
        y += m.row + s.s3;
        if unit(self.f) == 3 {
            for (i, title) in month_names(self.start).into_iter().enumerate() {
                let on = (i == 1) == (self.f == Frequency::MonthlyWeekday);
                let inside = (w - s.s4).max(0.);
                let wrap = text_width(&title, m.copy) > inside;
                let h = if wrap {
                    (para_height(&title, m.copy, inside) + s.s4).max(m.row)
                } else {
                    m.row
                };
                let stop = Stop::new(2 + i as u64, Rect::new(o.x, y, w, h), &title)
                    .chrome(Chrome::Choice(on))
                    .semantics(Semantics::new(AccessRole::Radio).checked(on))
                    .arrow();
                if wrap {
                    d.stop(stop.labelled(""));
                    d.para(o.x + s.s2, y + s.s2, inside, &title, m.copy, p.text);
                } else {
                    d.stop(stop);
                }
                y += h + s.s2;
            }
        }
        d.strong(
            Rect::new(o.x, y, w, m.copy + s.s1),
            "Ends",
            m.label,
            p.muted,
        );
        y += m.copy + s.s1;
        d.height = y - o.y;
        d
    }
    fn activate(&mut self, k: u64, _: &UiContext<'_>) -> EventResponse {
        match k {
            0 => self.every = self.every.saturating_sub(1).max(1),
            1 => self.every = self.every.saturating_add(1),
            2 => self.f = Frequency::Monthly,
            3 => self.f = Frequency::MonthlyWeekday,
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(Details);
const ENDS: [&str; 3] = ["No end", "On date", "After"];
fn endings(i: usize) -> SegmentedControl {
    SegmentedControl::new(ENDS.map(|s| SegmentOption::new(s, s)).into())
        .with_label("Ends")
        .with_selected(ENDS[i])
}
struct Count {
    shell: Shell,
    value: u32,
}
impl Model for Count {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "Occurrences"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named(format!("{} occurrences", self.value))
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let mut d = Doc::new();
        let h = metrics(ctx).row;
        counter(self.value, None, &mut d, Rect::new(o.x, o.y, w, h), ctx);
        d.height = h;
        d
    }
    fn activate(&mut self, k: u64, _: &UiContext<'_>) -> EventResponse {
        self.value = if k == 10 {
            self.value.saturating_sub(1).max(1)
        } else {
            self.value.saturating_add(1)
        };
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(Count);

/// Plain-language calendar recurrence editor. See [RepeatRule] for storage.
pub struct RepeatEditor {
    id: WidgetId,
    router: Router<usize>,
    tabs: SegmentedControl,
    picker: PickList,
    week: Week,
    details: Details,
    ends: SegmentedControl,
    end_picker: PickList,
    short_end: bool,
    count: Count,
    date: DatePicker,
    until: SimpleDate,
    compact: bool,
    rects: [Rect; 5],
    bounds: Rect,
    header: Doc,
    changed: bool,
    week_start: u8,
}
impl Default for RepeatEditor {
    fn default() -> Self {
        Self::new()
    }
}
impl RepeatEditor {
    /// A one-time event starting today. Use [Self::with_start] for an existing event.
    #[must_use]
    pub fn new() -> Self {
        let start = SimpleDate::today();
        let until = start.add_months(1);
        let mut date = DatePicker::new().with_label("Last date");
        date.set_date(until);
        let mut picker = PickList::new(UNITS).with_label("Frequency");
        picker.set_selected(0);
        let mut end_picker = PickList::new(ENDS).with_label("Ends");
        end_picker.set_selected(0);
        let mut days = [false; 7];
        days[((start.weekday() + 6) % 7) as usize] = true;
        Self {
            id: WidgetId::next(),
            router: Router::new(),
            tabs: segments(0),
            picker,
            week: Week {
                shell: Shell::new(),
                days,
            },
            details: Details {
                shell: Shell::new(),
                start,
                f: Frequency::Never,
                every: 1,
            },
            ends: endings(0),
            end_picker,
            short_end: false,
            count: Count {
                shell: Shell::new(),
                value: 2,
            },
            date,
            until,
            compact: false,
            rects: [Rect::ZERO; 5],
            bounds: Rect::ZERO,
            header: Doc::new(),
            changed: false,
            week_start: locale::current().first_weekday(),
        }
        .with_layers(Rc::new(RefCell::new(LayerStack::default())))
    }
    /// Share the host overlay stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.picker = self.picker.with_layers(layers.clone());
        self.end_picker = self.end_picker.with_layers(layers.clone());
        self.date = self.date.with_layers(layers);
        self
    }
    /// Window bounds for positioning the list and calendar.
    pub fn set_viewport(&mut self, r: Rect) {
        self.date.set_viewport(r);
        self.picker.set_viewport(r);
        self.end_picker.set_viewport(r);
    }
    /// Whether a menu or calendar is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.front().is_some()
    }
    fn front(&self) -> Option<usize> {
        if self.picker.is_open() {
            Some(0)
        } else if self.end_picker.is_open() {
            Some(3)
        } else if self.date.is_open() {
            Some(4)
        } else {
            None
        }
    }
    /// Set the event anchor before loading a rule. This seeds the weekday and proposed end.
    #[must_use]
    pub fn with_start(mut self, start: SimpleDate) -> Self {
        if SimpleDate::new(start.year, start.month, start.day).is_none() {
            return self;
        }
        self.details.start = start;
        self.week.days = [false; 7];
        self.week.days[((start.weekday() + 6) % 7) as usize] = true;
        self.until = start.add_months(1);
        self.date.set_date(self.until);
        self
    }
    /// Load a rule, with the same normalization as [Self::set_value].
    #[must_use]
    pub fn with_rule(mut self, rule: RepeatRule) -> Self {
        self.set_value(rule);
        self
    }
    /// Replace the draft without reporting a user edit. Counts and intervals start at one.
    pub fn set_value(&mut self, r: RepeatRule) {
        self.details.f = r.frequency;
        self.details.every = r.interval.max(1);
        self.week_start = r.week_start % 7;
        self.week.days = r.days;
        if !r.days.contains(&true) {
            self.week.days[((self.details.start.weekday() + 6) % 7) as usize] = true;
        }
        let ending = match r.end {
            RepeatEnd::Never => 0,
            RepeatEnd::After(n) => {
                self.count.value = n.max(1);
                2
            }
            RepeatEnd::Until(date) => {
                self.until = date;
                self.date.set_date(date);
                1
            }
        };
        self.ends = endings(ending);
        self.end_picker.set_selected(ending);
        self.tabs = segments(unit(r.frequency));
        self.picker.set_selected(unit(r.frequency));
        self.changed = false;
    }
    /// Current rule. While a date is incomplete this keeps the last valid end. Check [Self::is_valid] before saving.
    #[must_use]
    pub fn value(&self) -> RepeatRule {
        let d = &self.details;
        RepeatRule {
            frequency: d.f,
            interval: d.every,
            days: self.week.days,
            week_start: self.week_start,
            end: if d.f == Frequency::Never {
                RepeatEnd::Never
            } else {
                match self.ends.selected() {
                    Some("On date") => RepeatEnd::Until(self.until),
                    Some("After") => RepeatEnd::After(self.count.value),
                    _ => RepeatEnd::Never,
                }
            },
        }
    }
    /// A typed end must be a real date on or after the start.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.details.f == Frequency::Never
            || self.ends.selected() != Some("On date")
            || self.date.date().is_some_and(|d| d >= self.details.start)
    }
    /// Initial interval.
    #[must_use]
    pub fn with_interval(mut self, n: u32) -> Self {
        self.details.every = n.max(1);
        self
    }
    /// Weekly schedule with Monday at zero. An empty list turns off repetition.
    #[must_use]
    pub fn with_weekdays(mut self, days: impl IntoIterator<Item = usize>) -> Self {
        let mut r = self.value();
        r.days = [false; 7];
        for i in days {
            if let Some(day) = r.days.get_mut(i) {
                *day = true;
            }
        }
        r.frequency = if r.days.contains(&true) {
            Frequency::Weekly
        } else {
            Frequency::Never
        };
        self.set_value(r);
        self
    }
    /// Initial frequency by name, ignoring unknown names.
    #[must_use]
    pub fn with_frequency(mut self, name: &str) -> Self {
        if let Some(i) = UNITS.iter().position(|s| s.eq_ignore_ascii_case(name)) {
            self.set_value(RepeatRule {
                frequency: UNITS_TYPED[i],
                ..self.value()
            });
        }
        self
    }
    /// Name of the frequency.
    #[must_use]
    pub fn frequency(&self) -> &'static str {
        UNITS[unit(self.details.f)]
    }
    /// Interval in the selected units.
    #[must_use]
    pub fn interval(&self) -> u32 {
        self.details.every
    }
    /// Selected days with Monday at zero.
    pub fn weekdays(&self) -> impl Iterator<Item = usize> + '_ {
        (0..7).filter(|i| self.week.days[*i])
    }
    /// Whether the user changed a rule since the previous read.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// English rule with the local date format.
    #[must_use]
    pub fn summary(&self) -> String {
        let r = self.value();
        if r.frequency == Frequency::Never {
            return "Does not repeat".into();
        }
        let name = ["", "day", "week", "month", "year"][unit(r.frequency)];
        let mut summary = if r.interval == 1 {
            format!("Every {name}")
        } else {
            format!("Every {} {name}s", r.interval)
        };
        if r.frequency == Frequency::Weekly {
            let names = self
                .weekdays()
                .map(|i| WEEKDAY_NAMES[(i + 1) % 7])
                .collect::<Vec<_>>();
            if let Some((last, rest)) = names.split_last() {
                summary.push_str(" on ");
                if !rest.is_empty() {
                    summary.push_str(&rest.join(", "));
                    summary.push_str(" and ");
                }
                summary.push_str(last);
            }
        }
        if unit(r.frequency) == 3 {
            let pattern = &month_names(self.details.start)
                [usize::from(r.frequency == Frequency::MonthlyWeekday)];
            summary.push_str(" on ");
            summary.push_str(&pattern[3..]);
        }
        match r.end {
            RepeatEnd::After(n) => {
                summary.push_str(&format!(", {n} {}", if n == 1 { "time" } else { "times" }))
            }
            RepeatEnd::Until(d) => {
                let f = locale::current();
                summary.push_str(" until ");
                summary.push_str(&if d.year == self.details.start.year {
                    f.long_month_day(d)
                } else {
                    f.long_date(d)
                });
            }
            _ => {}
        }
        summary
    }
    fn parts(&self) -> [&dyn Widget; 5] {
        [
            if self.compact {
                &self.picker
            } else {
                &self.tabs
            },
            &self.week,
            &self.details,
            if self.short_end {
                &self.end_picker
            } else {
                &self.ends
            },
            if self.ends.selected() == Some("After") {
                &self.count
            } else {
                &self.date
            },
        ]
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let id = self.router.focused().map(|i| self.parts()[*i].id());
        self.router.paint_ctx(self.id, id, ctx)
    }
    fn short_end(width: f32, ctx: &UiContext<'_>) -> bool {
        let s = ctx.theme.spacing;
        let min = ENDS
            .iter()
            .map(|v| text_width(v, ctx.theme.type_scale.label) + s.s4)
            .fold(ctx.control_height(), f32::max);
        min * 3. + 2. * s.touch_gap > width
    }
    fn plan(&self, r: Rect, ctx: &UiContext<'_>) -> (Doc, [Rect; 5], bool) {
        let m = metrics(ctx);
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let mut d = Doc::new();
        // Leave room for a ten-character date and the calendar button.
        let date_width = text_width("12/31/2026", m.copy) + 2. * s.s3 + m.row + s.touch_gap;
        let pad = m.pad.min(((r.width - date_width) * 0.5).max(s.s1_5));
        let x = r.x + pad;
        let width = (r.width - 2. * pad).max(0.);
        let mut y = r.y + m.pad;
        d.strong(
            Rect::new(x, y, width, m.row),
            "Repeat",
            t.type_scale.heading,
            p.text,
        );
        y += m.row + s.s1;
        y += d.para(x, y, width, &self.summary(), m.copy, p.text) + s.s3;
        let free = Constraints::loose(Size::new(f32::INFINITY, f32::INFINITY));
        let tabs = self.tabs.measure(free, ctx);
        let compact = ctx.compact || tabs.width > width;
        let mut rects = [Rect::ZERO; 5];
        rects[0] = Rect::new(x, y, width, if compact { m.row } else { tabs.height });
        y = rects[0].bottom();
        if self.details.f == Frequency::Weekly {
            let inset = if r.width < self.week.preferred_width(ctx) {
                m.pad
            } else {
                m.pad.min((r.width - self.week.preferred_width(ctx)) * 0.5)
            };
            let w = r.width - 2. * inset;
            let h = self
                .week
                .measure(Constraints::loose(Size::new(w, f32::INFINITY)), ctx)
                .height;
            rects[1] = Rect::new(r.x + inset, y + s.s3, w, h);
            y = rects[1].bottom();
        }
        if self.details.f != Frequency::Never {
            let room = Constraints::loose(Size::new(width, f32::INFINITY));
            rects[2] = Rect::new(x, y + s.s3, width, self.details.measure(room, ctx).height);
            y = rects[2].bottom();
            let end_h = if Self::short_end(width, ctx) {
                m.row
            } else {
                self.ends.measure(room, ctx).height
            };
            rects[3] = Rect::new(x, y + s.s2, width, end_h);
            y = rects[3].bottom();
            if self.ends.selected() == Some("After") {
                rects[4] = Rect::new(x, y + s.s2, width, m.row);
                y = rects[4].bottom();
            } else if self.ends.selected() == Some("On date") {
                rects[4] = Rect::new(x, y + s.s2, width, self.date.measure(room, ctx).height);
                y = rects[4].bottom();
                if !self.is_valid() && !self.date.is_invalid() {
                    y += s.s2;
                    y += d.para(
                        x,
                        y,
                        width,
                        "Choose a date on or after the start",
                        m.copy,
                        p.text,
                    );
                }
            }
        }
        d.height = y - r.y + m.pad;
        d.card_behind(Rect::new(r.x, r.y, r.width, d.height), t);
        (d, rects, compact)
    }
    fn route(
        &mut self,
        ctx: &UiContext<'_>,
        mut deliver: impl FnMut(
            &mut Router<usize>,
            &mut [RouteItem<'_, usize>],
            &UiContext<'_>,
        ) -> EventResponse,
    ) -> EventResponse {
        let before = self.value();
        let child = self.child(ctx);
        let count = self.ends.selected() == Some("After");
        let parts: [&mut dyn Widget; 5] = [
            if self.compact {
                &mut self.picker
            } else {
                &mut self.tabs
            },
            &mut self.week,
            &mut self.details,
            if self.short_end {
                &mut self.end_picker
            } else {
                &mut self.ends
            },
            if count {
                &mut self.count
            } else {
                &mut self.date
            },
        ];
        let mut items = parts
            .into_iter()
            .zip(self.rects)
            .enumerate()
            .filter(|(_, (_, r))| !r.is_empty())
            .map(|(i, (w, r))| RouteItem::leaf(i, r, w))
            .collect::<Vec<_>>();
        let mut response = deliver(&mut self.router, &mut items, &child);
        if let Some(i) = self.end_picker.take_changed() {
            self.ends = endings(i);
        } else if self.ends.take_changed() {
            if let Some(i) = ENDS.iter().position(|s| Some(*s) == self.ends.selected()) {
                self.end_picker.set_selected(i);
            }
        }
        if let Some(i) = self.picker.take_changed() {
            self.tabs = segments(i);
            self.details.f = UNITS_TYPED[i];
        } else if self.tabs.take_changed() {
            if let Some(i) = UNITS.iter().position(|s| Some(*s) == self.tabs.selected()) {
                self.picker.set_selected(i);
                self.details.f = UNITS_TYPED[i];
            }
        }
        if let Some(d) = self.date.date().filter(|d| *d >= self.details.start) {
            self.until = d;
        }
        let changed = self.value() != before;
        response.needs_repaint |= changed;
        self.changed |= changed;
        response
    }
}
impl Widget for RepeatEditor {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 14.
        };
        c.constrain(Size::new(
            w,
            self.plan(Rect::new(0., 0., w, 0.), ctx).0.height,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (head, rects, compact) = self.plan(r, ctx);
        self.bounds = r;
        self.header = head;
        self.rects = rects;
        if self.compact != compact {
            self.picker.close();
        }
        self.compact = compact;
        let short_end = Self::short_end(rects[3].width, ctx);
        if !short_end || rects[3].is_empty() {
            self.end_picker.close();
        }
        self.short_end = short_end;
        let child = self.child(ctx);
        let count = self.ends.selected() == Some("After");
        let parts: [&mut dyn Widget; 5] = [
            if compact {
                &mut self.picker
            } else {
                &mut self.tabs
            },
            &mut self.week,
            &mut self.details,
            if self.short_end {
                &mut self.end_picker
            } else {
                &mut self.ends
            },
            if count {
                &mut self.count
            } else {
                &mut self.date
            },
        ];
        let children = parts
            .into_iter()
            .zip(rects)
            .filter(|(_, r)| !r.is_empty())
            .map(|(w, r)| w.layout(r, &child))
            .collect();
        LayoutNode::new(self.id, "RepeatEditor", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(self.summary())
                    .live(crate::LivePoliteness::Polite),
            )
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child = self.child(ctx);
        self.header
            .paint(c, ctx, &self.details.shell.nav, self.id, self.bounds);
        let parts = self.parts();
        // A menu or calendar may open above or below its field.
        let front = self.front();
        for i in (0..parts.len()).filter(|&i| Some(i) != front).chain(front) {
            if !self.rects[i].is_empty() {
                parts[i].paint(c, &child);
            }
        }
    }
    fn wants_tick(&self) -> bool {
        self.parts()
            .iter()
            .zip(self.rects)
            .any(|(w, r)| !r.is_empty() && w.wants_tick())
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.ends.selected() != Some("On date") || self.rects[4].is_empty() {
            None
        } else {
            self.date.ime_cursor_rect(&self.child(ctx))
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let id = self.id;
        let front = self.front();
        self.route(ctx, |router, items, child| {
            if !matches!(e, Event::Tick { .. }) {
                if let Some(top) = items.iter_mut().find(|x| Some(x.key) == front) {
                    return top.widget.handle_event(e, child);
                }
            }
            if matches!(e, Event::FocusGained) && router.focused().is_none() && ctx.is_focused(id) {
                router.traverse(id, items, false, ctx);
            }
            router.route(id, items, e, ctx)
        })
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.route(ctx, |router, items, child| {
            for item in items {
                let r = item.widget.handle_accessibility_action(target, a, child);
                if r.handled || r.request_focus {
                    router.set_focused(Some(item.key));
                    return r;
                }
            }
            EventResponse::IGNORED
        })
    }
}
