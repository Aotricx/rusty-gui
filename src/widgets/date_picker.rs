//! Interactive `DatePicker` with a date field in the owner's format and a month calendar grid.
use super::{
    Control, copy_size,
    dialog::{Layer, place, surface},
    label,
    phone::{Leaf, turned},
};
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, Insets, Key,
    LayerKind, LayerStack, LayoutNode, LivePoliteness, Point, Rect, Semantics, Size, TextBox,
    UiContext, Widget, WidgetId, WidgetRole, locale,
    overlay::{AnchorPlacement, without_window},
};
use std::{cell::RefCell, rc::Rc};

/// Proleptic Gregorian date in the range 0001-01-01 through 9999-12-31.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SimpleDate {
    /// Four-digit year.
    pub year: i32,
    /// Calendar month, January = 1.
    pub month: u8,
    /// Day of the month, starting at 1.
    pub day: u8,
}
impl SimpleDate {
    /// Constructs a date if all three components are valid.
    #[must_use]
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        ((1..=9999).contains(&year) && (1..=Self::days_in_month(year, month)).contains(&day))
            .then_some(Self { year, month, day })
    }
    /// Gregorian leap-year rule with century exceptions.
    #[must_use]
    pub const fn is_leap_year(year: i32) -> bool {
        year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
    }
    /// Number of days in a month, or zero for an invalid month.
    #[must_use]
    pub const fn days_in_month(year: i32, month: u8) -> u8 {
        match month {
            2 if Self::is_leap_year(year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            _ => 0,
        }
    }
    /// Parses an exact ASCII YYYY-MM-DD date without normalizing invalid days.
    #[must_use]
    pub fn parse_iso(s: &str) -> Option<Self> {
        if s.len() != 10
            || !s.bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
        {
            return None;
        }
        Self::new(
            s[..4].parse().ok()?,
            s[5..7].parse().ok()?,
            s[8..].parse().ok()?,
        )
    }
    /// Formats a valid date as YYYY-MM-DD.
    #[must_use]
    pub fn format_iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
    /// Computes the weekday using Sakamoto's rule, with Sunday = 0.
    #[must_use]
    pub fn weekday(self) -> u8 {
        let offsets = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = i64::from(self.year) - i64::from(self.month < 3);
        let m = usize::from(self.month.clamp(1, 12) - 1);
        (y + y / 4 - y / 100 + y / 400 + offsets[m] + i64::from(self.day)).rem_euclid(7) as u8
    }
    fn before_year(year: i32) -> i32 {
        let y = year - 1;
        y * 365 + y / 4 - y / 100 + y / 400
    }
    /// Adds signed days, saturating at the endpoints of the four-digit range.
    #[must_use]
    pub fn add_days(self, delta: i32) -> Self {
        let year = self.year.clamp(1, 9999);
        let ordinal = Self::before_year(year)
            + (1..self.month.clamp(1, 12))
                .map(|m| i32::from(Self::days_in_month(year, m)))
                .sum::<i32>()
            + i32::from(self.day)
            - 1;
        let target = ordinal
            .saturating_add(delta)
            .clamp(0, Self::before_year(10000) - 1);
        // Bound the work even for offsets spanning many Gregorian cycles.
        let (mut lo, mut hi) = (1, 10000);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if Self::before_year(mid) <= target {
                lo = mid
            } else {
                hi = mid
            }
        }
        let mut day = target - Self::before_year(lo) + 1;
        let mut month = 1;
        while day > i32::from(Self::days_in_month(lo, month)) {
            day -= i32::from(Self::days_in_month(lo, month));
            month += 1;
        }
        Self {
            year: lo,
            month,
            day: day as u8,
        }
    }
    /// Adds months, clamping the day to the target month's last day.
    #[must_use]
    pub fn add_months(self, delta: i32) -> Self {
        let value = ((self.year.clamp(1, 9999) - 1) * 12 + i32::from(self.month) - 1)
            .saturating_add(delta)
            .clamp(0, 9999 * 12 - 1);
        let year = value / 12 + 1;
        let month = (value % 12 + 1) as u8;
        Self {
            year,
            month,
            day: self.day.clamp(1, Self::days_in_month(year, month)),
        }
    }
    /// The day on the clock of the person. Where the system does not tell its time zone, the day
    /// in UTC.
    #[must_use]
    pub fn today() -> Self {
        #[cfg(windows)]
        if let Some(today) = crate::platform::locale::today() {
            return today;
        }
        #[cfg(target_arch = "wasm32")]
        let days = crate::platform::portable::local_days();
        #[cfg(not(target_arch = "wasm32"))]
        let days = {
            use crate::civil::{local_utc_offset_now, unix_now};
            let now = unix_now() + i64::from(local_utc_offset_now());
            now.div_euclid(86_400).max(0)
        };
        Self {
            year: 1970,
            month: 1,
            day: 1,
        }
        .add_days(i32::try_from(days).unwrap_or(i32::MAX))
    }
}

const WEEK: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/// Editable date field with a calendar. The field, the first day of the week and the names follow
/// [`crate::locale`]; a date typed as YYYY-MM-DD is understood everywhere. Arrow Down opens the
/// calendar. Page Up/Down changes month, Shift+Page Up/Down changes year and Enter commits the day.
pub struct DatePicker {
    layer: Layer,
    field: TextBox,
    toggle: Control,
    anchor: Rect,
    error_box: Rect,
    error_id: WidgetId,
    viewport: Option<Rect>,
    popup: Option<Rect>,
    popup_id: WidgetId,
    cursor: SimpleDate,
    prev: Control,
    next: Control,
    days: [Control; 31],
    weekdays: [Rect; 7],
    header: Rect,
    marked: Vec<SimpleDate>,
    bare: bool,
    chosen: Option<SimpleDate>,
    leaf: Leaf,
    /// Where the month stands.
    month: Rect,
    /// The [`locale::revision`] the field was written under.
    written: u64,
}
impl Default for DatePicker {
    fn default() -> Self {
        Self::new()
    }
}
impl DatePicker {
    /// Creates a blank field. The first calendar view is the present month.
    #[must_use]
    pub fn new() -> Self {
        let layer = Layer::new();
        Self {
            field: TextBox::new()
                .with_label("Date")
                .with_placeholder(locale::current().date_hint()),
            layer,
            toggle: Control::new(),
            anchor: Rect::ZERO,
            error_box: Rect::ZERO,
            error_id: WidgetId::next(),
            viewport: None,
            popup: None,
            popup_id: WidgetId::next(),
            cursor: SimpleDate::today(),
            prev: Control::new(),
            next: Control::new(),
            days: std::array::from_fn(|_| Control::new()),
            weekdays: [Rect::ZERO; 7],
            header: Rect::ZERO,
            marked: vec![],
            bare: false,
            chosen: None,
            leaf: Leaf::default(),
            month: Rect::ZERO,
            written: locale::revision(),
        }
    }
    /// Sets the accessible name of the date field, normally its visible label (`"Due date"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.field = self.field.with_label(label);
        self
    }
    /// Attaches the shared host stack before opening.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(layers);
        self
    }
    /// Sets the available window bounds for popup placement.
    pub fn set_viewport(&mut self, v: Rect) {
        self.viewport = Some(v)
    }
    /// Returns a valid typed or chosen date.
    #[must_use]
    pub fn date(&self) -> Option<SimpleDate> {
        self.chosen
    }
    /// Sets a valid date and closes the popup. Invalid component values are ignored.
    pub fn set_date(&mut self, d: SimpleDate) {
        if SimpleDate::new(d.year, d.month, d.day).is_none() {
            return;
        }
        self.cursor = d;
        self.chosen = Some(d);
        self.write(d);
        self.field.set_error(false);
        self.close();
    }
    fn write(&mut self, d: SimpleDate) {
        let text = locale::current().numeric_date(d);
        let end = text.len();
        self.field.set_value(text);
        self.field.set_caret(end);
    }
    /// Writes the date again when the owner changed the format, so it keeps its meaning.
    fn follow_locale(&mut self) {
        let now = locale::revision();
        if std::mem::replace(&mut self.written, now) != now {
            self.field.set_placeholder(locale::current().date_hint());
            if let Some(d) = self.chosen {
                self.write(d);
            }
        }
    }
    fn error() -> String {
        format!("Invalid date ({})", locale::current().date_hint())
    }
    /// Current field text, including incomplete input.
    #[must_use]
    pub fn value(&self) -> &str {
        self.field.value()
    }
    /// Whether the field contains a non-empty invalid date.
    #[must_use]
    pub fn is_invalid(&self) -> bool {
        self.field.is_error()
    }
    /// Highlighted date, independent of the field until selection.
    #[must_use]
    pub fn cursor(&self) -> SimpleDate {
        self.cursor
    }
    /// Whether the calendar is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.popup.is_some()
    }
    /// Current popup bounds excluding the field.
    #[must_use]
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.popup
    }
    /// Dismisses the calendar without changing the field.
    pub fn close(&mut self) {
        self.layer.remove();
        self.popup = None;
        self.prev.reset();
        self.next.reset();
        for d in &mut self.days {
            d.reset()
        }
    }
    fn field_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: ctx.is_focused(self.id()).then(|| self.field.id()),
            ..*ctx
        }
    }
    fn open(&mut self, ctx: &UiContext<'_>) {
        self.cursor = self.date().unwrap_or(self.cursor);
        self.position(ctx)
    }
    fn count(&self) -> usize {
        SimpleDate::days_in_month(self.cursor.year, self.cursor.month) as usize
    }
    fn position(&mut self, ctx: &UiContext<'_>) {
        let window = self.viewport.or_else(crate::overlay::popup_area);
        let size = Self::month_size(window.map_or(f32::INFINITY, |v| v.width), ctx);
        let mut anchor = self.anchor;
        if self.is_invalid() {
            anchor.height = self.error_box.bottom() - anchor.y
        }
        let viewport = self.viewport;
        let place = || place(anchor, size, viewport, AnchorPlacement::BottomStart, ctx);
        let mut r = place();
        let mut fits = self.arrange_month(r, ctx);
        if !fits && viewport.is_none() {
            // A month cannot scroll, so in a window this small it is cut off.
            r = without_window(place);
            fits = self.arrange_month(r, ctx);
        }
        if fits {
            self.popup = Some(r);
            self.layer
                .register(LayerKind::Popover, vec![self.anchor, r], true);
        } else {
            self.close()
        }
    }
    /// The side of a day. Seven full ones may be too wide for a small phone or with larger text,
    /// and then they take what there is, down to the smallest target of a desktop.
    fn day_side(width: f32, ctx: &UiContext<'_>) -> f32 {
        let full = ctx.control_height();
        full.min((width / 7.).floor().max(crate::probe::MIN_DESKTOP_TARGET))
    }
    fn full_target(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            crate::probe::MIN_COMPACT_TARGET
        } else {
            crate::probe::MIN_DESKTOP_TARGET
        }
    }
    fn month_size(width: f32, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let h = Self::day_side(width, ctx);
        let pad = s.s2;
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        let weekday_h = ctx.theme.control_heights.xs;
        Size::new(
            h * 7. + gap * 6. + pad * 2.,
            h * 7. + gap * 6. + weekday_h + pad * 2.,
        )
    }
    fn arrange_month(&mut self, r: Rect, ctx: &UiContext<'_>) -> bool {
        self.month = r;
        let h = Self::day_side(r.width, ctx);
        let pad = ctx.theme.spacing.s2;
        let weekday_h = ctx.theme.control_heights.xs;
        // Preserve touch targets. Compress gutters only when seven columns
        // cannot fit with full spacing on the smallest phones.
        let spare = (r.width - h * 7.).max(0.);
        let xpad = if ctx.compact {
            pad.min(spare / 8.)
        } else {
            pad.min(spare * 0.5)
        };
        let inner = r.inset(Insets::symmetric(xpad, pad));
        let dx = (inner.width - h) / 6.;
        let dy = (inner.height - h - weekday_h) / 6.;
        if dx < h || dy < h {
            return false;
        }
        let header = r.inset(Insets::all(pad));
        // There is room for these two on every phone.
        let side = h.max(Self::full_target(ctx));
        self.prev.bounds = Rect::new(header.x, header.y, side, side);
        self.next.bounds = Rect::new(header.right() - side, header.y, side, side);
        self.header = Rect::new(header.x + side, header.y, header.width - 2. * side, side);
        let first = locale::current().week_column(
            SimpleDate {
                day: 1,
                ..self.cursor
            }
            .weekday(),
        ) as usize;
        for (i, box_) in self.weekdays.iter_mut().enumerate() {
            *box_ = Rect::new(inner.x + i as f32 * dx, inner.y + dy, h, weekday_h);
        }
        let count = self.count();
        for (i, d) in self.days.iter_mut().enumerate() {
            let index = i + first;
            d.bounds = if i < count {
                Rect::new(
                    inner.x + (index % 7) as f32 * dx,
                    inner.y + weekday_h + (index / 7 + 1) as f32 * dy,
                    h,
                    h,
                )
            } else {
                Rect::ZERO
            };
        }
        true
    }
    fn navigate(&mut self, k: Key, shift: bool, ctx: &UiContext<'_>) -> bool {
        let d = self.cursor;
        let column = i32::from(locale::current().week_column(d.weekday()));
        self.cursor = match k {
            Key::ArrowLeft => d.add_days(-1),
            Key::ArrowRight => d.add_days(1),
            Key::ArrowUp => d.add_days(-7),
            Key::ArrowDown => d.add_days(7),
            Key::Home => d.add_days(-column),
            Key::End => d.add_days(6 - column),
            Key::PageUp => d.add_months(if shift { -12 } else { -1 }),
            Key::PageDown => d.add_months(if shift { 12 } else { 1 }),
            Key::Enter | Key::Character(' ') => {
                self.set_date(d);
                return true;
            }
            _ => return false,
        };
        for cell in &mut self.days {
            cell.reset()
        }
        if self.is_open() {
            self.position(ctx);
        }
        true
    }
    pub(super) fn paint_button(c: &mut Canvas<'_>, button: &Control, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = button.bounds;
        let radii = CornerRadii::all(t.radii.control());
        let fill = if button.pressed {
            p.press
        } else if button.hovered {
            p.hover
        } else {
            p.surface_control
        };
        c.fill_rounded_rect(r, radii, fill);
        c.stroke_rounded_rect(r, radii, t.border_width(), p.control_border(button.hovered));
    }
    fn calendar_events(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let inactive = UiContext {
            focused: None,
            ..*ctx
        };
        if let Some(by) = self.leaf.swipe(e, self.month) {
            if by != 0 {
                self.navigate(if by < 0 { Key::PageUp } else { Key::PageDown }, false, ctx);
            }
            return turned(by);
        }
        let (mut response, prev) = self.prev.handle(e, &inactive);
        let (next_response, next) = self.next.handle(e, &inactive);
        response = response.merge(next_response);
        if prev || next {
            self.navigate(if prev { Key::PageUp } else { Key::PageDown }, false, ctx);
            return EventResponse::HANDLED_REPAINT;
        }
        for i in 0..self.count() {
            let (r, chosen) = self.days[i].handle(e, &inactive);
            response = response.merge(r);
            if chosen {
                self.set_date(SimpleDate {
                    day: i as u8 + 1,
                    ..self.cursor
                });
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        response
    }
}
impl Widget for DatePicker {
    fn id(&self) -> WidgetId {
        self.layer.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 8.,
            // The line below the field is there only while the date is wrong.
            if self.is_invalid() {
                ctx.control_height() + ctx.theme.spacing.s6
            } else {
                ctx.control_height()
            },
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.follow_locale();
        let t = ctx.theme;
        let p = &t.palette;
        let h = ctx.control_height();
        let gap = if ctx.compact {
            t.spacing.touch_gap
        } else {
            t.spacing.s2
        };
        self.anchor = Rect::new(r.x, r.y, r.width, h);
        self.toggle.bounds = Rect::new(r.right() - h, r.y, h, h);
        self.error_box = Rect::new(r.x, r.y + h, r.width, t.spacing.s6);
        let input = self
            .field
            .layout(Rect::new(r.x, r.y, r.width - gap - h, h), ctx);
        let mut root = LayoutNode::new(self.id(), "DatePicker", WidgetRole::Container, r);
        root.children.push(input);
        root.children.push(
            LayoutNode::new(
                self.toggle.id,
                "Calendar",
                WidgetRole::Control,
                self.toggle.bounds,
            )
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named("Show calendar")
                    .expanded(self.is_open()),
            ),
        );
        if self.is_invalid() {
            let role = if r.bottom() < self.error_box.bottom() {
                WidgetRole::Overlay
            } else {
                WidgetRole::Text
            };
            root.children.push(
                LayoutNode::new(self.error_id, Self::error(), role, self.error_box)
                    .with_semantics(
                        Semantics::new(AccessRole::Alert)
                            .named(Self::error())
                            .live(LivePoliteness::Assertive),
                    )
                    .with_contrast(p.text, p.bg, false),
            );
        }
        if self.is_open() {
            self.position(ctx)
        }
        if let Some(popup) = self.popup {
            let calendar = self.month_node(self.popup_id, WidgetRole::Overlay, popup, ctx);
            root.children.push(calendar)
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        self.field.paint(c, &self.field_context(ctx));
        Self::paint_button(c, &self.toggle, ctx);
        let center = self.toggle.bounds.center();
        let icon = Rect::new(center.x - s.s2, center.y - s.s2, s.s4, s.s4);
        c.stroke_rounded_rect(icon, CornerRadii::all(t.radii.xs), t.focus_width, p.text);
        c.draw_line(
            Point::new(icon.x, icon.y + s.s1_5),
            Point::new(icon.right(), icon.y + s.s1_5),
            t.focus_width,
            p.text,
        );
        for dx in [-s.s1, s.s1] {
            c.draw_line(
                Point::new(center.x + dx, icon.y - s.s0_5),
                Point::new(center.x + dx, icon.y + s.s0_5),
                t.focus_width,
                p.text,
            )
        }
        if self.is_invalid() {
            label(
                c,
                self.error_box,
                &Self::error(),
                t.type_scale.label,
                if p.danger.contrast_ratio(p.bg) >= 4.5 {
                    p.danger
                } else {
                    p.text
                },
                false,
            )
        }
        let Some(popup) = self.popup else { return };
        self.paint_month(c, popup, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.is_open() {
            return None;
        }
        self.field.ime_cursor_rect(&self.field_context(ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focus = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let mut response = EventResponse::IGNORED;
        if let Some(popup) = self.popup {
            if !self.layer.top() {
                return response;
            }
            if let Some(r) = self.layer.dismissal(e) {
                self.close();
                return if matches!(e, Event::KeyDown { .. }) {
                    focus
                } else {
                    r
                };
            }
            match e {
                Event::FocusLost | Event::KeyDown { key: Key::Tab, .. } => {
                    self.close();
                    response.needs_repaint = true;
                }
                Event::KeyDown { key, modifiers, .. }
                    if self.navigate(*key, modifiers.shift, ctx) =>
                {
                    return focus;
                }
                Event::PointerDown { pos, .. }
                    if !popup.contains(*pos) && self.field.bounds().contains(*pos) =>
                {
                    self.close();
                    response.needs_repaint = true;
                }
                Event::TextInput(_) => {
                    self.close();
                    response.needs_repaint = true
                }
                _ => {
                    response = self.calendar_events(e, ctx);
                    if response.handled {
                        return response;
                    }
                    if matches!(e, Event::PointerDown { pos, .. } if popup.contains(*pos)) {
                        return focus;
                    }
                }
            }
        } else if ctx.is_focused(self.id())
            && matches!(
                e,
                Event::KeyDown {
                    key: Key::ArrowDown | Key::ArrowUp | Key::Enter,
                    ..
                }
            )
        {
            self.open(ctx);
            return focus;
        }
        let (r, activated) = self.toggle.handle(
            e,
            &UiContext {
                focused: None,
                ..*ctx
            },
        );
        response = response.merge(r);
        if activated {
            if self.is_open() {
                self.close()
            } else {
                self.open(ctx)
            }
            return focus;
        }
        if r.handled {
            return response;
        }
        let result = self.field.handle_event(e, &self.field_context(ctx));
        if result.handled {
            let date = locale::current().parse_date(self.field.value());
            self.chosen = date;
            self.field
                .set_error(!self.value().is_empty() && date.is_none());
            if let Some(d) = date {
                self.cursor = d
            }
        }
        response.merge(result)
    }
}

impl DatePicker {
    fn month_node(
        &self,
        id: WidgetId,
        role: WidgetRole,
        popup: Rect,
        ctx: &UiContext<'_>,
    ) -> LayoutNode {
        let p = &ctx.theme.palette;
        let mut calendar = LayoutNode::new(id, "Month", role, popup)
            .with_semantics(Semantics::new(AccessRole::Group).named("Choose a date"))
            .with_contrast(p.text, p.surface_overlay, false);
        for (b, name) in [(&self.prev, "Previous month"), (&self.next, "Next month")] {
            calendar.children.push(
                LayoutNode::new(b.id, name, WidgetRole::Control, b.bounds)
                    .with_semantics(Semantics::new(AccessRole::Button).named(name))
                    .with_contrast(p.text, p.surface_control, false),
            );
        }
        let chosen = self.date();
        let formats = locale::current();
        // Days narrower than a finger have no space left to grow into, as in `DateRangePicker`.
        let role = if self.days[0].bounds.width < Self::full_target(ctx) {
            WidgetRole::Text
        } else {
            WidgetRole::Control
        };
        for (i, d) in self.days[..self.count()].iter().enumerate() {
            let day = i as u8 + 1;
            let selected = chosen == Some(SimpleDate { day, ..self.cursor });
            let (fg, bg) = if selected {
                (p.accent_text, p.accent)
            } else {
                (p.text, p.surface_overlay)
            };
            calendar.children.push(
                LayoutNode::new(d.id, day.to_string(), role, d.bounds)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(formats.full_date(SimpleDate { day, ..self.cursor }))
                            .selected(selected)
                            .described(
                                if self
                                    .marked
                                    .binary_search(&SimpleDate { day, ..self.cursor })
                                    .is_ok()
                                {
                                    "Has events"
                                } else {
                                    ""
                                },
                            ),
                    )
                    .with_contrast(fg, bg, false),
            );
        }

        calendar
    }
    fn paint_month(&self, c: &mut Canvas<'_>, popup: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        if self.is_open() {
            surface(c, popup, CornerRadii::all(t.radii.lg), 3, ctx)
        } else {
            if !self.bare {
                let corners = CornerRadii::all(t.radii.lg);
                c.fill_rounded_rect(popup, corners, p.surface_overlay);
                c.stroke_rounded_rect(popup, corners, t.border_width(), p.border);
            }
        }
        for (button, sign) in [(&self.prev, -1.), (&self.next, 1.)] {
            Self::paint_button(c, button, ctx);
            let mid = button.bounds.center();
            for dy in [-s.s1, s.s1] {
                c.draw_line(
                    Point::new(mid.x - sign * s.s0_5, mid.y + dy),
                    Point::new(mid.x + sign * s.s0_5, mid.y),
                    t.focus_width,
                    p.text,
                )
            }
        }
        let formats = locale::current();
        let title = formats.month_year(self.cursor);
        let fits = |size| {
            crate::font::measure_text(&title, size, crate::FontWeight::Medium).width
                <= self.header.width
        };
        let size = [t.type_scale.copy_lg, t.type_scale.copy]
            .into_iter()
            .find(|size| fits(*size))
            .unwrap_or(t.type_scale.label);
        label(c, self.header, &title, size, p.text, true);
        for (day, r) in formats.week().into_iter().zip(self.weekdays) {
            label(c, r, WEEK[day as usize], t.type_scale.label, p.muted, true)
        }
        let chosen = self.date();
        for (i, day) in self.days[..self.count()].iter().enumerate() {
            let date = SimpleDate {
                day: i as u8 + 1,
                ..self.cursor
            };
            let selected = Some(date) == chosen;
            // When seven columns squeeze the day buttons, give the digits the
            // space normally reserved for the gutters around the highlight.
            let inset = if day.bounds.width < ctx.control_height() {
                s.s0_5
            } else if ctx.compact {
                s.s2
            } else {
                s.s1
            };
            let r = day.bounds.inset(Insets::all(inset));
            let radii = CornerRadii::all(if t.radii.circle {
                t.radii.pill
            } else {
                t.radii.lg
            })
            .inner(inset);
            if date == self.cursor && ctx.is_focus_visible(self.id()) {
                c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus)
            }
            let bg = if selected {
                p.accent
            } else if day.pressed {
                p.press
            } else if day.hovered {
                p.hover
            } else if self.bare {
                Color::TRANSPARENT
            } else {
                p.surface_overlay
            };
            c.fill_rounded_rect(r, radii, bg);
            let ink = if selected { p.accent_text } else { p.text };
            if day.pressed {
                c.stroke_rounded_rect(r, radii, t.focus_width, ink)
            }
            label(
                c,
                day.bounds,
                &date.day.to_string(),
                copy_size(ctx),
                ink,
                true,
            );
            if self.marked.binary_search(&date).is_ok() {
                let y = (r.bottom() + s.s1).min(day.bounds.bottom() - s.s0_5);
                c.fill_circle(Point::new(r.center().x, y), s.s0_5, p.text)
            }
        }
    }
}

/// A persistent month calendar whose weeks begin where [`crate::locale`] says. Arrow keys move the cursor,
/// Page Up/Down changes month, Shift+Page Up/Down changes year and Enter selects the day.
pub struct Calendar {
    grid: DatePicker,
    bounds: Rect,
}
impl Default for Calendar {
    fn default() -> Self {
        Self::new()
    }
}
impl Calendar {
    /// Selects today's date in UTC initially.
    #[must_use]
    pub fn new() -> Self {
        let mut grid = DatePicker::new();
        grid.set_date(grid.cursor);
        Self {
            grid,
            bounds: Rect::ZERO,
        }
    }
    /// Leaves out the panel behind the month, for a column that is a surface already.
    #[must_use]
    pub fn without_frame(mut self) -> Self {
        self.grid.bare = true;
        self
    }
    /// Indicate days containing events without changing the selection.
    #[must_use]
    pub fn with_events(mut self, dates: impl IntoIterator<Item = SimpleDate>) -> Self {
        self.grid.marked = dates.into_iter().collect();
        self.grid.marked.sort_unstable();
        self.grid.marked.dedup();
        self
    }
    /// Initializes the selection and the visible month.
    #[must_use]
    pub fn with_date(mut self, date: SimpleDate) -> Self {
        self.set_date(date);
        self
    }
    /// Selects a valid day and reveals its month.
    pub fn set_date(&mut self, date: SimpleDate) {
        self.grid.set_date(date)
    }
    /// Committed selection, independent of month navigation.
    #[must_use]
    pub fn date(&self) -> SimpleDate {
        self.grid.date().unwrap_or(self.grid.cursor)
    }
    /// Day highlighted for keyboard navigation.
    #[must_use]
    pub fn cursor(&self) -> SimpleDate {
        self.grid.cursor()
    }
}
impl Widget for Calendar {
    fn id(&self) -> WidgetId {
        self.grid.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(DatePicker::month_size(c.max_width, ctx))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !self.grid.arrange_month(r, ctx) {
            self.bounds = Rect::ZERO;
            return LayoutNode::new(self.id(), "Calendar", WidgetRole::Container, r);
        }
        self.bounds = r;
        let mut node = self
            .grid
            .month_node(self.id(), WidgetRole::Container, r, ctx);
        node.label = "Calendar".into();
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if !self.bounds.is_empty() {
            self.grid.paint_month(c, self.bounds, ctx)
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(action, crate::AccessAction::Press) {
            let grid = &self.grid;
            let hit = [&grid.prev, &grid.next]
                .into_iter()
                .chain(grid.days[..grid.count()].iter())
                .find(|control| control.id == target)
                .map(|control| control.bounds.center());
            if let Some(pos) = hit {
                return crate::widget::pointer_action(self, pos, ctx);
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.bounds.is_empty() {
            return EventResponse::IGNORED;
        }
        if let Event::KeyDown { key, modifiers, .. } = e {
            if ctx.is_focused(self.id()) && self.grid.navigate(*key, modifiers.shift, ctx) {
                return EventResponse::HANDLED_REPAINT;
            }
        }
        self.grid.calendar_events(e, ctx)
    }
}
