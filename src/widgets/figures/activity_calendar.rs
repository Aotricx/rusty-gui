//! A year of days, each as dark as it was busy.
use super::write_number;
use crate::widgets::{Control, line_label};
use crate::{
    AccessRole, AccessValue, Canvas, Color, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, Key, LayoutNode, MouseButton, Point, Rect, Semantics, SimpleDate, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole, civil::days_from_civil, font, input::CursorIcon,
    locale,
};

const LEVELS: usize = 4;

/// Every day as a small square in columns of weeks, the busier the stronger its color, as on the
/// profile page of a code host.
///
/// It shows as many weeks as fit, the last ones first. The line below names the day under the
/// pointer or the keyboard cursor, so nothing depends on telling two shades apart. Weeks begin
/// on the day the region of the person begins them.
///
/// ```
/// use rusty_gui::{ActivityCalendar, SimpleDate};
/// if let Some(today) = SimpleDate::new(2026, 5, 20) {
///     let counts = (0..365).map(|day| day % 7);
///     let calendar = ActivityCalendar::new(today, counts).with_unit("commit", "commits");
///     assert_eq!(calendar.count_on(today), Some(0));
/// }
/// ```
#[derive(Debug)]
pub struct ActivityCalendar {
    control: Control,
    end: SimpleDate,
    counts: Vec<u32>,
    /// The least count of each level.
    steps: [u32; LEVELS],
    total: u64,
    unit: [String; 2],
    label: String,
    color: Option<Color>,
    active: Option<usize>,
    hover: Option<usize>,
    pressed: Option<SimpleDate>,
    grid: Grid,
}
/// Where the days are, worked out by the last layout.
#[derive(Debug, Clone, Default)]
struct Grid {
    rect: Rect,
    pitch: f32,
    cell: f32,
    weeks: usize,
    /// Row of the last day.
    last_row: usize,
    /// First letters of the days, and the names of the months with their columns.
    days: Vec<(usize, String)>,
    months: Vec<(usize, String)>,
}
impl ActivityCalendar {
    /// One count for each day, the last one for `end`.
    #[must_use]
    pub fn new(end: SimpleDate, counts: impl IntoIterator<Item = u32>) -> Self {
        let mut calendar = Self {
            control: Control::new(),
            end,
            counts: Vec::new(),
            steps: [1; LEVELS],
            total: 0,
            unit: ["event".into(), "events".into()],
            label: "Activity".into(),
            color: None,
            active: None,
            hover: None,
            pressed: None,
            grid: Grid::default(),
        };
        calendar.set_counts(end, counts);
        calendar
    }
    /// Replaces the counts, the last one for `end`.
    pub fn set_counts(&mut self, end: SimpleDate, counts: impl IntoIterator<Item = u32>) {
        self.end = end;
        self.counts = counts.into_iter().collect();
        self.total = self.counts.iter().map(|c| u64::from(*c)).sum();
        // By quarters of the busy days, so that one wild day does not make all others pale.
        let mut busy: Vec<u32> = self.counts.iter().copied().filter(|c| *c > 0).collect();
        busy.sort_unstable();
        for (i, step) in self.steps.iter_mut().enumerate() {
            *step = busy.get(busy.len() * i / LEVELS).copied().unwrap_or(1);
        }
        self.steps[0] = 1;
        for i in 1..LEVELS {
            self.steps[i] = self.steps[i].max(self.steps[i - 1] + 1);
        }
        (self.active, self.hover) = (None, None);
    }
    /// What is counted, for one and for many.
    #[must_use]
    pub fn with_unit(mut self, one: impl Into<String>, many: impl Into<String>) -> Self {
        self.unit = [one.into(), many.into()];
        self
    }
    /// The name of the calendar for a screen reader, "Activity" unless you say otherwise.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// The color of the busiest days instead of the accent.
    #[must_use]
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
    /// The count of a day, if the calendar has that day.
    #[must_use]
    pub fn count_on(&self, date: SimpleDate) -> Option<u32> {
        let day = |d: SimpleDate| days_from_civil(d.year, d.month, d.day);
        let back = usize::try_from(day(self.end) - day(date)).ok()?;
        let at = self.counts.len().checked_sub(back + 1)?;
        Some(self.counts[at])
    }
    /// Sum of all days.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total
    }
    /// The day under the pointer or the keyboard cursor.
    #[must_use]
    pub fn active_date(&self) -> Option<SimpleDate> {
        self.hover.or(self.active).map(|i| self.date(i))
    }
    /// The day the person pressed, once.
    pub fn take_pressed(&mut self) -> Option<SimpleDate> {
        self.pressed.take()
    }
    fn date(&self, i: usize) -> SimpleDate {
        self.end
            .add_days(-((self.counts.len() - 1).saturating_sub(i) as i32))
    }
    /// From none to four.
    fn level(&self, count: u32) -> usize {
        self.steps.iter().filter(|s| count >= **s).count()
    }
    fn ink(&self, level: usize, t: &Theme) -> Color {
        let p = &t.palette;
        if level == 0 {
            return p.surface.mix(p.border_subtle, 0.6);
        }
        let full = self.color.unwrap_or(p.accent);
        p.surface.mix(full, [0., 0.38, 0.58, 0.78, 1.][level])
    }
    fn words(&self, i: usize) -> String {
        let count = self.counts[i];
        let date = locale::current().full_date(self.date(i));
        let unit = &self.unit[usize::from(count != 1)];
        let count = match count {
            0 => "No".into(),
            n => write_number(f64::from(n), 0, [',', '.']),
        };
        format!("{count} {unit} on {date}")
    }
    fn summary(&self) -> String {
        let unit = &self.unit[usize::from(self.total != 1)];
        let write = |n: f64| write_number(n, 0, [',', '.']);
        let days = self.counts.len();
        let day = if days == 1 { "day" } else { "days" };
        if self.total == 0 {
            return format!("No {unit}");
        }
        format!(
            "{} {unit} in {} {day}",
            write(self.total as f64),
            write(days as f64)
        )
    }
    fn small(t: &Theme) -> (f32, f32) {
        let size = t.type_scale.meta.max(12.);
        (size, font::line_height(size))
    }
    fn cell(ctx: &UiContext<'_>) -> (f32, f32) {
        let s = ctx.theme.spacing;
        if ctx.compact {
            (s.s4, s.s1)
        } else {
            (s.s3, s.s0_5 * 1.5)
        }
    }
    /// Room for the names of the days.
    fn side(t: &Theme) -> f32 {
        let formats = locale::current();
        let size = Self::small(t).0;
        // Any seven days have all the names.
        let day = SimpleDate {
            year: 2024,
            month: 1,
            day: 1,
        };
        let wide = (0..7).map(|i| {
            let name = Self::day_name(&formats.weekday_month_day(day.add_days(i)));
            font::measure_text(&name, size, FontWeight::Regular).width
        });
        wide.fold(t.spacing.s8, |most, w| most.max(w.ceil() + t.spacing.s1))
    }
    fn day_name(date: &str) -> String {
        date.chars().take_while(|c| c.is_alphabetic()).collect()
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let formats = locale::current();
        let (cell, gap) = Self::cell(ctx);
        let pitch = cell + gap;
        let row = Self::small(t).1;
        let left = Self::side(t);
        let fits = ((r.width - left + gap) / pitch).max(0.) as usize;
        let last_row = usize::from(formats.week_column(self.end.weekday()));
        let first = self.counts.len().saturating_sub(last_row + 1);
        let all = first.div_ceil(7) + usize::from(!self.counts.is_empty());
        let weeks = all.min(fits);
        let mut grid = Grid {
            rect: Rect::new(
                r.x + left,
                r.y + row + t.spacing.s1,
                (weeks as f32 * pitch - gap).max(0.),
                7. * pitch - gap,
            ),
            pitch,
            cell,
            weeks,
            last_row,
            ..Grid::default()
        };
        let week = formats.week();
        for row in [1, 3, 5] {
            let day = self.end.add_days(row as i32 - last_row as i32);
            debug_assert_eq!(week[row], day.weekday());
            let name = Self::day_name(&formats.weekday_month_day(day));
            grid.days.push((row, name));
        }
        let mut before = None;
        for column in 0..weeks {
            let back = (weeks - 1 - column) as i32 * 7 + last_row as i32;
            let date = self.end.add_days(-back);
            let month = (date.year, date.month);
            if before.is_some_and(|b| b != month) || (column == 0 && date.day <= 14) {
                let room = grid.months.last().is_none_or(|(c, _)| column - c >= 3);
                if room && weeks - column >= 2 {
                    let name = formats.month_day(date);
                    let name: String = name
                        .chars()
                        .filter(|c| !c.is_ascii_digit() && *c != '.' && *c != ',')
                        .collect();
                    grid.months.push((column, name.trim().into()));
                }
            }
            before = Some(month);
        }
        self.grid = grid;
    }
    /// Which day is at a column and row, if the calendar has it.
    fn at(&self, column: usize, row: usize) -> Option<usize> {
        let g = &self.grid;
        let from_end = (g.weeks.checked_sub(column + 1)? * 7 + g.last_row).checked_sub(row)?;
        (self.counts.len()).checked_sub(from_end + 1)
    }
    fn hit(&self, pos: Point) -> Option<usize> {
        let g = &self.grid;
        if !g.rect.contains_half_open(pos) {
            return None;
        }
        let column = ((pos.x - g.rect.x) / g.pitch) as usize;
        let row = ((pos.y - g.rect.y) / g.pitch) as usize;
        self.at(column, row)
    }
    /// The oldest day that is shown.
    fn oldest(&self) -> usize {
        let g = &self.grid;
        (self.counts.len()).saturating_sub(g.weeks.saturating_sub(1) * 7 + g.last_row + 1)
    }
    fn place(&self, i: usize) -> Rect {
        let g = &self.grid;
        let from_end = self.counts.len() - 1 - i;
        // Counted from the end of the last week, which may still lie ahead.
        let back = from_end + 6 - g.last_row;
        let (column, row) = (g.weeks - 1 - back / 7, 6 - back % 7);
        let x = g.rect.x + column as f32 * g.pitch;
        Rect::new(x, g.rect.y + row as f32 * g.pitch, g.cell, g.cell)
    }
}
impl Widget for ActivityCalendar {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let (cell, gap) = Self::cell(ctx);
        let weeks = (self.counts.len() + 6).div_ceil(7).max(1) + 1;
        let wide = Self::side(t) + weeks as f32 * (cell + gap) - gap;
        let row = Self::small(t).1;
        let high = 7. * (cell + gap) - gap + 2. * row + t.spacing.s1 + t.spacing.s2;
        c.constrain(Size::new(wide, high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let days = self.counts.len();
        let semantics = if days > 1 {
            let now = self.active.unwrap_or(days - 1);
            let text = match self.active {
                Some(i) => self.words(i),
                None => self.summary(),
            };
            Semantics::new(AccessRole::Slider)
                .with_role_description("calendar")
                .with_value(AccessValue::Number {
                    now: now as f64,
                    min: 0.,
                    max: (days - 1) as f64,
                    step: 1.,
                    text: Some(text),
                })
        } else {
            Semantics::new(AccessRole::Image).with_text_value(self.summary())
        };
        LayoutNode::new(self.id(), "ActivityCalendar", WidgetRole::Control, r)
            .with_interactive(days > 1)
            .with_contrast(p.muted, p.surface, false)
            .with_semantics(semantics.named(&self.label))
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let r = self.control.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let g = &self.grid;
        let (size, row) = Self::small(t);
        let write = |c: &mut Canvas<'_>, x: f32, y: f32, text: &str| {
            c.draw_text(text, Point::new(x, y), size, FontWeight::Regular, p.muted);
        };
        for (column, name) in &g.months {
            write(c, g.rect.x + *column as f32 * g.pitch, r.y, name);
        }
        for (line, name) in &g.days {
            let y = g.rect.y + *line as f32 * g.pitch + (g.cell - row) * 0.5;
            write(c, r.x, y, name);
        }
        let round = CornerRadii::all((g.cell * 0.22).min(t.radii.xs));
        if g.weeks > 0 {
            for i in self.oldest()..self.counts.len() {
                let ink = self.ink(self.level(self.counts[i]), t);
                c.fill_rounded_rect(self.place(i), round, ink);
            }
        }
        let chosen = self.hover.or(self.active);
        if let Some(i) = chosen.filter(|i| g.weeks > 0 && *i >= self.oldest()) {
            let ink = if self.hover.is_none() && ctx.is_focus_visible(self.id()) {
                p.focus
            } else {
                p.text
            };
            let place = self.place(i);
            c.stroke_rounded_rect(place, round, t.focus_width, ink);
        }
        // The key on the right, the words in what is left.
        let y = g.rect.bottom() + s.s2;
        let word = |text: &str| font::measure_text(text, size, FontWeight::Regular).width;
        let key = (LEVELS + 1) as f32 * g.pitch;
        let (less, more) = (word("Less"), word("More"));
        let wide = less + more + key + s.s1_5 * 2.;
        let (text, ink) = match chosen {
            Some(i) => (self.words(i), p.text),
            None => (self.summary(), p.muted),
        };
        let long = |text: &str| {
            let words = font::measure_text(text, size, FontWeight::Medium)
                .width
                .ceil();
            words + 1. + s.s3
        };
        let mut room = r.width;
        // The key keeps its place, and makes room while the words of a day are longer.
        let left = long(&self.summary()).max(s.s8 * 5.);
        let mut x = r.right().min(g.rect.right()).max(r.x + left + wide) - wide;
        if x + wide <= r.right() && x - r.x >= long(&text) {
            room = x - r.x - s.s3;
            write(c, x, y, "Less");
            x += less + s.s1_5;
            for level in 0..=LEVELS {
                let place = Rect::new(x, y + (row - g.cell) * 0.5, g.cell, g.cell);
                c.fill_rounded_rect(place, round, self.ink(level, t));
                x += g.pitch;
            }
            write(c, x + s.s1_5, y, "More");
        }
        let line = Rect::new(r.x, y, room, row);
        line_label(c, line, &text, size, FontWeight::Medium, ink, false);
        if self.active.is_none() {
            self.control.focus(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.counts.is_empty() {
            return EventResponse::IGNORED;
        }
        let (mut r, _) = self.control.handle(e, ctx);
        let old = (self.hover, self.active);
        match e {
            Event::PointerMove(pos) => {
                self.hover = self.hit(*pos);
                r.cursor = self.hover.map(|_| CursorIcon::Pointer);
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.hit(*pos).filter(|_| r.handled) {
                    self.active = Some(i);
                    self.pressed = Some(self.date(i));
                }
            }
            Event::FocusLost => (self.hover, self.active) = (None, None),
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let last = self.counts.len() - 1;
                let first = self.oldest();
                let at = self.active.unwrap_or(last);
                let to = match key {
                    _ if self.active.is_none() && matches!(key, Key::ArrowUp | Key::ArrowLeft) => {
                        last
                    }
                    Key::ArrowUp => at.saturating_sub(1),
                    Key::ArrowDown => at + 1,
                    Key::ArrowLeft => at.checked_sub(7).unwrap_or(at),
                    Key::ArrowRight if at + 7 <= last => at + 7,
                    Key::ArrowRight => at,
                    Key::Home => first,
                    Key::End => last,
                    Key::Enter | Key::Character(' ') if self.active.is_some() => {
                        self.pressed = Some(self.date(at));
                        at
                    }
                    Key::Escape if self.active.is_some() => {
                        self.active = None;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    _ => return EventResponse::IGNORED,
                };
                self.active = Some(to.clamp(first, last));
                self.hover = None;
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        r.needs_repaint |= old != (self.hover, self.active);
        r
    }
}
