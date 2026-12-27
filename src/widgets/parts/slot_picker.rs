use super::{
    Act, Controls, Deed, Tone, button, draw_lines, lines_height, part_access, plate, ring, wrap,
};
use crate::widgets::{line_label, phone::Leaf};
use crate::{
    AccessAction, AccessRole, IconName, Semantics, SimpleDate, font, prelude::*, widgets::draw_icon,
};

/// A time that can be booked on a [`SlotDay`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotTime {
    minute: u16,
    text: String,
    full: bool,
}
impl SlotTime {
    /// A free time of the day.
    #[must_use]
    pub fn new(hour: u8, minute: u8) -> Self {
        Self {
            minute: u16::from(hour.min(23)) * 60 + u16::from(minute.min(59)),
            text: String::new(),
            full: false,
        }
    }
    /// A second line, such as a price or "2 left".
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// Whether somebody else has it.
    #[must_use]
    pub fn with_full(mut self, full: bool) -> Self {
        self.full = full;
        self
    }
    /// Minutes after midnight.
    #[must_use]
    pub fn minute(&self) -> u16 {
        self.minute
    }
    /// Whether somebody else has it.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.full
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Times {
    /// Nobody asked for them yet, or they are on their way.
    Loading,
    Ready(Vec<SlotTime>),
    Failed,
}
/// A day of a [`SlotPicker`] with its times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotDay {
    date: SimpleDate,
    times: Times,
}
impl SlotDay {
    /// A day with its times. Without any it is closed.
    #[must_use]
    pub fn new(date: SimpleDate, slots: impl IntoIterator<Item = SlotTime>) -> Self {
        let mut slots: Vec<_> = slots.into_iter().collect();
        slots.sort_by_key(|s| s.minute);
        slots.dedup_by_key(|s| s.minute);
        Self {
            date,
            times: Times::Ready(slots),
        }
    }
    /// A day whose times are not known yet. [`SlotPicker::take_load`] says when to get them.
    #[must_use]
    pub fn loading(date: SimpleDate) -> Self {
        Self {
            date,
            times: Times::Loading,
        }
    }
    fn slots(&self) -> &[SlotTime] {
        match &self.times {
            Times::Ready(slots) => slots,
            _ => &[],
        }
    }
    fn free(&self) -> usize {
        self.slots().iter().filter(|s| !s.full).count()
    }
    fn is_ready(&self) -> bool {
        matches!(self.times, Times::Ready(_))
    }
}

/// The words of a [`SlotPicker`], for other languages. Times and months follow [`crate::locale`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotWords {
    /// The days of the week from Sunday, short enough to stand above a number.
    pub days: [String; 7],
    /// The names of the three parts of a day: until noon, until 17:00 and after that.
    pub parts: [String; 3],
    /// The two buttons that go to earlier and later days.
    pub turn: [String; 2],
    /// Read for a day. `{}` stands for how many times are free.
    pub free: String,
    /// Read for a day without a free time.
    pub none: String,
    /// Shown for a day without a free time.
    pub empty: String,
    /// The button that goes to the next day with a free time. `{}` stands for the day.
    pub next: String,
    /// Shown when the times did not arrive.
    pub failed: String,
    /// The button that asks for them again.
    pub again: String,
    /// Read while the times are on their way.
    pub loading: String,
    /// Read for a time that somebody else has. `{}` stands for the time.
    pub full: String,
    /// Read for a time that somebody else has when one can wait for it.
    pub wait: String,
}
impl Default for SlotWords {
    fn default() -> Self {
        Self {
            days: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].map(Into::into),
            parts: ["Morning", "Afternoon", "Evening"].map(Into::into),
            turn: ["Earlier days", "Later days"].map(Into::into),
            free: "{} times free".into(),
            none: "nothing free".into(),
            empty: "Nothing is free on this day.".into(),
            next: "Go to {}".into(),
            failed: "The times did not arrive.".into(),
            again: "Try again".into(),
            loading: "The times are on their way".into(),
            full: "{}, taken".into(),
            wait: "{}, taken, tell me when it is free".into(),
        }
    }
}

const BACK: usize = 0;
const ON: usize = 1;
const HELP: usize = 2;
const DAYS: usize = 16;
const TIMES: usize = 1 << 20;

/// Days in a strip and the free times of one of them, to book a table, a doctor or a van.
///
/// Give it as many days as can be booked. Only those that a person opens have to be loaded. Read
/// [`SlotPicker::take_change`] after every event.
pub struct SlotPicker {
    id: WidgetId,
    days: Vec<SlotDay>,
    open: usize,
    /// The first day of the strip that shows.
    from: usize,
    across: usize,
    at: Animated<f32>,
    chosen: Option<(SimpleDate, u16)>,
    waiting: Option<Vec<(SimpleDate, u16)>>,
    words: SlotWords,
    changed: bool,
    waited: Option<(SimpleDate, u16, bool)>,
    load: Option<SimpleDate>,
    controls: Controls,
    leaf: Leaf,
    bounds: Rect,
    strip: Rect,
    /// The labels of the parts of the day, and where the times are.
    labels: Vec<(usize, Rect)>,
}
impl std::fmt::Debug for SlotPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlotPicker")
            .field("days", &self.days.len())
            .field("day", &self.day())
            .field("selected", &self.chosen)
            .finish_non_exhaustive()
    }
}
impl SlotPicker {
    /// Opens the first day with a free time, or the first one that is still loading.
    #[must_use]
    pub fn new(days: impl IntoIterator<Item = SlotDay>) -> Self {
        let mut days: Vec<_> = days.into_iter().collect();
        days.sort_by_key(|d| d.date);
        days.dedup_by_key(|d| d.date);
        let useful = |d: &SlotDay| d.free() > 0 || !d.is_ready();
        let open = days.iter().position(useful).unwrap_or(0);
        let mut picker = Self {
            id: WidgetId::next(),
            days,
            open,
            from: open,
            across: 7,
            at: Animated::new(open as f32, Pace::Normal, Easing::EaseOutCubic),
            chosen: None,
            waiting: None,
            words: SlotWords::default(),
            changed: false,
            waited: None,
            load: None,
            controls: Controls::default(),
            leaf: Leaf::default(),
            bounds: Rect::ZERO,
            strip: Rect::ZERO,
            labels: Vec::new(),
        };
        picker.ask();
        picker
    }
    /// Lets a person choose a time that somebody else has, to hear when it is free again.
    #[must_use]
    pub fn with_waiting_list(mut self) -> Self {
        self.waiting = Some(Vec::new());
        self
    }
    /// A time that is chosen already.
    #[must_use]
    pub fn with_selected(mut self, date: SimpleDate, hour: u8, minute: u8) -> Self {
        self.set_selected(Some((date, u16::from(hour) * 60 + u16::from(minute))));
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: SlotWords) -> Self {
        self.words = words;
        self
    }
    /// The day whose times show.
    #[must_use]
    pub fn day(&self) -> Option<SimpleDate> {
        self.days.get(self.open).map(|d| d.date)
    }
    /// Shows the times of a day.
    pub fn set_day(&mut self, date: SimpleDate) {
        if let Some(i) = self.days.iter().position(|d| d.date == date) {
            self.go(i);
        }
    }
    /// The chosen day and minute after midnight.
    #[must_use]
    pub fn selected(&self) -> Option<(SimpleDate, u16)> {
        self.chosen
    }
    /// Chooses a time and opens its day, or takes the choice back.
    pub fn set_selected(&mut self, selected: Option<(SimpleDate, u16)>) {
        self.chosen = selected;
        if let Some((date, _)) = selected {
            self.set_day(date);
        }
    }
    /// Replaces the times of a day. A chosen time that is gone now is no longer chosen, and
    /// [`SlotPicker::take_change`] says so.
    pub fn set_slots(&mut self, date: SimpleDate, slots: impl IntoIterator<Item = SlotTime>) {
        let Some(day) = self.days.iter_mut().find(|d| d.date == date) else {
            return;
        };
        *day = SlotDay::new(date, slots);
        let lost = |(d, m): (SimpleDate, u16)| {
            d == date && !day.slots().iter().any(|s| s.minute == m && !s.full)
        };
        if self.chosen.is_some_and(lost) {
            self.chosen = None;
            self.changed = true;
        }
    }
    /// The times of a day did not arrive. A person can ask for them again.
    pub fn set_failed(&mut self, date: SimpleDate) {
        if let Some(day) = self.days.iter_mut().find(|d| d.date == date) {
            day.times = Times::Failed;
        }
    }
    /// Whether another time was chosen since the last call, or the chosen one was lost.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// A taken time that a person waits for since the last call, or no longer waits for.
    pub fn take_waiting(&mut self) -> Option<(SimpleDate, u16, bool)> {
        self.waited.take()
    }
    /// A day that was opened and whose times are wanted now.
    pub fn take_load(&mut self) -> Option<SimpleDate> {
        self.load.take()
    }
    fn ask(&mut self) {
        let day = self.days.get(self.open);
        if let Some(day) = day.filter(|d| d.times == Times::Loading) {
            self.load = Some(day.date);
        }
    }
    fn go(&mut self, day: usize) {
        self.open = day;
        self.reveal();
        self.ask();
    }
    fn reveal(&mut self) {
        if self.open < self.from || self.open >= self.from + self.across {
            // Whole pages, so that the days keep their places.
            self.from = self.open / self.across * self.across;
        }
        self.from = self.from.min(self.last());
    }
    fn last(&self) -> usize {
        self.days.len().saturating_sub(self.across)
    }
    fn turn(&mut self, by: i32) {
        let by = by as isize * self.across as isize;
        self.from = self.from.saturating_add_signed(by).min(self.last());
    }
    fn is_waiting(&self, date: SimpleDate, minute: u16) -> bool {
        let all = self.waiting.as_deref().unwrap_or_default();
        all.contains(&(date, minute))
    }
    fn next_free(&self) -> Option<usize> {
        let after = (self.open + 1..self.days.len()).chain(0..self.open);
        let mut after = after.filter(|i| self.days[*i].free() > 0);
        after.next()
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let Act::Press(key) = act else { return };
        match key {
            BACK => self.turn(-1),
            ON => self.turn(1),
            HELP => match self.days.get_mut(self.open) {
                Some(day) if day.times == Times::Failed => {
                    day.times = Times::Loading;
                    self.ask();
                }
                _ => {
                    if let Some(next) = self.next_free() {
                        self.go(next);
                        self.controls.set_focus(Some(DAYS + next));
                    }
                }
            },
            TIMES.. => {
                let Some(day) = self.days.get(self.open) else {
                    return;
                };
                let Some(slot) = day.slots().get(key - TIMES) else {
                    return;
                };
                let at = (day.date, slot.minute);
                if !slot.full {
                    self.changed |= self.chosen != Some(at);
                    self.chosen = Some(at);
                } else if let Some(all) = &mut self.waiting {
                    let before = all.len();
                    all.retain(|w| *w != at);
                    let waits = all.len() == before;
                    if waits {
                        all.push(at);
                    }
                    self.waited = Some((at.0, at.1, waits));
                }
            }
            _ => self.go((key - DAYS).min(self.days.len().saturating_sub(1))),
        }
    }
    /// How high a day of the strip is.
    fn day_height(t: &Theme) -> f32 {
        let s = t.spacing;
        let words = font::line_height(t.type_scale.label) + font::line_height(t.type_scale.copy_lg);
        words + s.s2 * 2. + s.s1_5
    }
    fn grid(&self, day: &SlotDay, wide: f32, ctx: &UiContext<'_>) -> Grid {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let formats = crate::locale::current();
        let (mut least, mut lines) = (s.s8 * 2.25, 1.);
        for slot in day.slots() {
            let words = formats.minutes(slot.minute);
            let own = font::measure_text(&words, t.type_scale.copy, FontWeight::Medium).width;
            least = least.max(own + s.s3 * 2.);
            if !slot.text.is_empty() {
                let more = font::measure_text(&slot.text, t.type_scale.label, FontWeight::Regular);
                least = least.max(more.width + s.s2 * 2.);
                lines = 2.;
            }
        }
        let gap = s.s2;
        let across = (((wide + gap) / (least + gap)) as usize).clamp(1, 8);
        let high = if lines > 1. {
            let both = font::line_height(t.type_scale.copy) + font::line_height(t.type_scale.label);
            (both + s.s1_5 * 2.).max(ctx.control_height())
        } else {
            ctx.control_height().max(t.control_heights.md + s.s1)
        };
        Grid {
            across,
            gap,
            wide: (wide - gap * (across - 1) as f32) / across as f32,
            high,
            label: font::line_height(t.type_scale.copy) + s.s1_5,
            between: s.s4,
        }
    }
    /// What shows below the strip when there are no times: the words and the button.
    fn help(&self) -> Option<(&str, Option<String>)> {
        let day = self.days.get(self.open)?;
        match &day.times {
            Times::Failed => Some((&self.words.failed, Some(self.words.again.clone()))),
            Times::Ready(_)
                if day.free() == 0 && self.waiting.is_none()
                    || day.is_ready() && day.slots().is_empty() =>
            {
                let next = self.next_free().map(|i| {
                    let date = crate::locale::current().weekday_month_day(self.days[i].date);
                    self.words.next.replace("{}", &date)
                });
                Some((&self.words.empty, next))
            }
            _ => None,
        }
    }
    /// The times of a day by its parts, with where each one is counted from the top.
    fn times(&self, day: &SlotDay, r: Rect, g: &Grid, mut put: impl FnMut(Piece, Rect)) -> f32 {
        let mut y = r.y;
        for part in 0..3 {
            let mut n = 0;
            for (i, slot) in day.slots().iter().enumerate() {
                if part_of(slot.minute) != part {
                    continue;
                }
                if n == 0 {
                    y += if y > r.y { g.between } else { 0. };
                    put(Piece::Part(part), Rect::new(r.x, y, r.width, g.label));
                    y += g.label;
                }
                let (column, row) = ((n % g.across) as f32, (n / g.across) as f32);
                let x = r.x + column * (g.wide + g.gap);
                let top = y + row * (g.high + g.gap);
                put(Piece::Time(i), Rect::new(x, top, g.wide, g.high));
                n += 1;
            }
            if n > 0 {
                y += n.div_ceil(g.across) as f32 * (g.high + g.gap) - g.gap;
            }
        }
        y - r.y
    }
    /// How high the times are. The tallest day decides, so that nothing below jumps.
    fn times_height(&self, wide: f32, ctx: &UiContext<'_>) -> f32 {
        let r = Rect::new(0., 0., wide, 0.);
        let of = |d: &SlotDay| self.times(d, r, &self.grid(d, wide, ctx), |_, _| {});
        let most = self.days.iter().map(of).fold(0., f32::max);
        most.max(ctx.control_height() * 3.)
    }
}
fn part_of(minute: u16) -> usize {
    match minute / 60 {
        0..12 => 0,
        12..17 => 1,
        _ => 2,
    }
}
#[derive(Clone, Copy)]
enum Piece {
    Part(usize),
    Time(usize),
}
struct Grid {
    across: usize,
    gap: f32,
    wide: f32,
    high: f32,
    label: f32,
    between: f32,
}
impl Widget for SlotPicker {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let wide = c.max_width.min(s.s8 * 20.);
        let high = ctx.control_height() + s.s2 + Self::day_height(t) + s.s5;
        c.constrain(Size::new(
            wide,
            (high + self.times_height(wide, ctx)).ceil(),
        ))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.bounds = r;
        self.controls.start();
        let side = ctx.control_height();
        let least = if ctx.compact {
            t.control_heights.touch
        } else {
            s.s8 + s.s5
        };
        let across = ((r.width / least) as usize).clamp(1, if ctx.compact { 7 } else { 14 });
        self.across = across.min(self.days.len().max(1));
        self.reveal();
        if t.motion.reduced {
            self.at.snap_to(self.from as f32);
        }
        // The two buttons at the right above the strip.
        if self.last() > 0 {
            let [back, on] = self.words.turn.clone();
            for (key, name, x, can) in [
                (BACK, back, r.right() - side * 2. - s.s1, self.from > 0),
                (ON, on, r.right() - side, self.from < self.last()),
            ] {
                let at = Rect::new(x, r.y, side, side);
                self.controls.add(key, at, name, Deed::Press, can);
            }
        }
        self.strip = Rect::new(r.x, r.y + side + s.s2, r.width, Self::day_height(t));
        let wide = r.width / self.across as f32;
        let formats = crate::locale::current();
        for i in self.from..(self.from + self.across).min(self.days.len()) {
            let day = &self.days[i];
            let x = r.x + (i - self.from) as f32 * wide;
            let at = Rect::new(x, self.strip.y, wide, self.strip.height);
            let mut name = formats.long_weekday_month_day(day.date);
            let free = day.free();
            let more = match &day.times {
                Times::Ready(_) if free == 0 => self.words.none.clone(),
                Times::Ready(_) => self.words.free.replace("{}", &free.to_string()),
                _ => String::new(),
            };
            if !more.is_empty() {
                name = format!("{name}, {more}");
            }
            let picked = Deed::Pick(i == self.open);
            self.controls.add(DAYS + i, at, name, picked, true);
        }
        self.controls.next_row();
        let top = self.strip.bottom() + s.s5;
        let area = Rect::new(r.x, top, r.width, (r.bottom() - top).max(0.));
        let mut pieces = Vec::new();
        self.labels.clear();
        let help = self.help().map(|h| h.1);
        if let Some(day) = self.days.get(self.open).filter(|_| help.is_none()) {
            let g = self.grid(day, r.width, ctx);
            self.times(day, area, &g, |piece, at| pieces.push((piece, at)));
        }
        let mut texts = Vec::new();
        for (piece, at) in pieces {
            let i = match piece {
                Piece::Part(part) => {
                    self.labels.push((part, at));
                    texts.push((self.words.parts[part].clone(), at));
                    continue;
                }
                Piece::Time(i) => i,
            };
            let day = &self.days[self.open];
            let slot = &day.slots()[i];
            let on = (day.date, slot.minute);
            let mut name = formats.minutes(slot.minute);
            if !slot.text.is_empty() {
                name = format!("{name}, {}", slot.text);
            }
            let (name, deed, can) = match (slot.full, &self.waiting) {
                (false, _) => (name, Deed::Pick(self.chosen == Some(on)), true),
                (true, Some(_)) => {
                    let waits = Deed::Toggle(self.is_waiting(on.0, on.1));
                    (self.words.wait.replace("{}", &name), waits, true)
                }
                (true, None) => (
                    self.words.full.replace("{}", &name),
                    Deed::Pick(false),
                    false,
                ),
            };
            self.controls.add(TIMES + i, at, name, deed, can);
        }
        if let Some(Some(words)) = help {
            let size = t.type_scale.copy;
            let wide = font::measure_text(&words, size, FontWeight::Medium).width + s.s4 * 2.;
            let wide = wide.min(area.width);
            let y = area.y + font::line_height(size) + s.s3 + s.s2;
            let at = Rect::new(area.center().x - wide * 0.5, y, wide, side);
            self.controls.add(HELP, at, words, Deed::Press, true);
        }
        let mut children = self.controls.nodes();
        for (words, at) in texts {
            let node = LayoutNode::new(self.id, words, WidgetRole::Text, at);
            children.push(node.with_contrast(p.muted, p.bg, false));
        }
        if let Some((words, _)) = self.help() {
            let at = Rect::new(
                area.x,
                area.y + s.s2,
                area.width,
                font::line_height(t.type_scale.copy),
            );
            children.push(
                LayoutNode::new(self.id, words, WidgetRole::Text, at)
                    .with_semantics(Semantics::new(AccessRole::Status).named(words)),
            );
        } else if self.days.get(self.open).is_some_and(|d| !d.is_ready()) {
            let words = &self.words.loading;
            children.push(
                LayoutNode::new(self.id, words, WidgetRole::Text, area)
                    .with_semantics(Semantics::new(AccessRole::Status).named(words)),
            );
        }
        LayoutNode::new(self.id, "SlotPicker", WidgetRole::Container, r).with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.bounds;
        let formats = crate::locale::current();
        let side = ctx.control_height();
        if let Some(day) = self.days.get(self.from) {
            let name = formats.month_year(day.date);
            let wide = r.width - side * 2. - s.s3;
            let at = Rect::new(r.x, r.y, wide.max(0.), side);
            let size = t.type_scale.copy_lg;
            line_label(c, at, &name, size, FontWeight::SemiBold, p.text, false);
        }
        for (key, icon) in [(BACK, IconName::ChevronLeft), (ON, IconName::ChevronRight)] {
            if !self.controls.has(key) {
                continue;
            }
            let at = self.controls.rect(key);
            let look = self.controls.look(self.id, key, ctx);
            let round = CornerRadii::all(t.radii.control());
            let can = self.controls.enabled(key);
            if can && (look.hover || look.press) {
                c.fill_rounded_rect(at, round, plate(look, p.surface, t));
            }
            ring(c, at, round, look, t);
            let ink = if can { p.text } else { p.border_strong };
            draw_icon(c, super::middle(at, s.s4), icon, t.focus_width * 0.75, ink);
        }
        self.paint_strip(c, ctx);
        for (part, at) in &self.labels {
            let at = Rect {
                height: at.height - s.s1_5,
                ..*at
            };
            let words = &self.words.parts[*part];
            let size = t.type_scale.copy;
            line_label(c, at, words, size, FontWeight::Medium, p.muted, false);
        }
        self.paint_times(c, ctx);
        let top = self.strip.bottom() + s.s5;
        if let Some((words, _)) = self.help() {
            let words = wrap(words, (t.type_scale.copy, FontWeight::Regular), r.width);
            let wide = words.size.width.min(r.width);
            let at = Rect::new(
                r.center().x - wide * 0.5,
                top + s.s2,
                wide + 1.,
                lines_height(&words, 1),
            );
            draw_lines(c, &words, at, 1, p.muted);
            if self.controls.has(HELP) {
                let at = self.controls.rect(HELP);
                let look = self.controls.look(self.id, HELP, ctx);
                let name = match self.help() {
                    Some((_, Some(name))) => name,
                    _ => String::new(),
                };
                button(c, at, &name, (Tone::Quiet, look, true), t);
            }
        } else if self.days.get(self.open).is_some_and(|d| !d.is_ready()) {
            // Where the times are going to be.
            let high = side.max(t.control_heights.md + s.s1);
            let across = ((r.width + s.s2) / (s.s8 * 2.25 + s.s2)).floor().max(1.);
            let wide = (r.width - s.s2 * (across - 1.)) / across;
            let round = CornerRadii::all(t.radii.control());
            for i in 0..(across as usize * 2) {
                let (x, y) = (i as f32 % across, (i as f32 / across).floor());
                let at = Rect::new(r.x + x * (wide + s.s2), top + y * (high + s.s2), wide, high);
                c.fill_rounded_rect(at, round, p.surface_sunken);
            }
        }
    }
    fn wants_tick(&self) -> bool {
        self.at.value() != self.from as f32
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            let before = self.at.value();
            self.at.set_target(self.from as f32, &ctx.theme.motion);
            self.at.advance(dt_ms, &ctx.theme.motion);
            return EventResponse {
                needs_repaint: before != self.at.value(),
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        if let Some(by) = self.leaf.swipe(e, self.strip) {
            self.turn(by);
            return EventResponse {
                request_tick: self.wants_tick(),
                ..crate::widgets::phone::turned(by)
            };
        }
        // The arrows go on past the last day that shows.
        if let (Event::KeyDown { key, .. }, Some(at)) = (e, self.controls.focused()) {
            let by = match key {
                Key::ArrowLeft | Key::ArrowUp => -1,
                Key::ArrowRight | Key::ArrowDown => 1,
                _ => 0,
            };
            if by != 0 && (DAYS..DAYS + self.days.len()).contains(&at) {
                let last = self.days.len() - 1;
                self.go(self.open.saturating_add_signed(by).min(last));
                self.controls.set_focus(Some(DAYS + self.open));
                return EventResponse {
                    request_tick: self.wants_tick(),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response.request_tick |= self.wants_tick();
        response
    }
    part_access!();
}
impl SlotPicker {
    fn paint_strip(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let wide = self.strip.width / self.across as f32;
        let moving = self.at.value() != self.from as f32;
        if moving {
            c.push_clip(self.strip);
        }
        let first = self.at.value().floor().max(0.) as usize;
        for i in first..(first + self.across + 1).min(self.days.len()) {
            let x = self.strip.x + (i as f32 - self.at.value()) * wide;
            if x + wide <= self.strip.x + 0.5 || x >= self.strip.right() - 0.5 {
                continue;
            }
            let day = &self.days[i];
            let cell = Rect::new(x, self.strip.y, wide, self.strip.height);
            let plate_wide = (wide - s.s1).min(s.s8 * 2.);
            let r = Rect::new(
                cell.center().x - plate_wide * 0.5,
                cell.y,
                plate_wide,
                cell.height,
            );
            let round = CornerRadii::all(t.radii.lg);
            let look = self.controls.look(self.id, DAYS + i, ctx);
            let open = i == self.open;
            let shut = day.is_ready() && day.free() == 0;
            let (ink, quiet) = match () {
                () if open => (p.accent_text, p.accent_text),
                () if shut => (p.muted, p.muted),
                () => (p.text, p.muted),
            };
            if open {
                c.fill_rounded_rect(r, round, p.accent);
            } else if look.hover || look.press {
                c.fill_rounded_rect(r, round, plate(look, p.surface, t));
            }
            ring(c, r, round, look, t);
            let name = &self.words.days[usize::from(day.date.weekday() % 7)];
            let size = t.type_scale.label;
            let mut y = r.y + s.s2;
            let line = Rect::new(r.x, y, r.width, font::line_height(size));
            line_label(c, line, name, size, FontWeight::Medium, quiet, true);
            y = line.bottom();
            let size = t.type_scale.copy_lg;
            let line = Rect::new(r.x, y, r.width, font::line_height(size));
            let number = day.date.day.to_string();
            line_label(c, line, &number, size, FontWeight::SemiBold, ink, true);
            // One, two or three dots for how much is free, and a line for nothing.
            let (o, d) = (Point::new(r.center().x, line.bottom() + s.s1), s.s1);
            if shut {
                let half = s.s1;
                let (a, b) = (Point::new(o.x - half, o.y), Point::new(o.x + half, o.y));
                c.draw_line(a, b, t.focus_width * 0.75, quiet);
            } else if day.is_ready() {
                let n = match day.free() {
                    0..=2 => 1,
                    3..=6 => 2,
                    _ => 3,
                };
                let tone = if open { p.accent_text } else { p.accent };
                for k in 0..n {
                    let x = o.x + (k as f32 - (n - 1) as f32 * 0.5) * (d + s.s0_5);
                    c.fill_circle(Point::new(x, o.y), d * 0.5, tone);
                }
            }
        }
        if moving {
            c.pop_clip();
        }
    }
    fn paint_times(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let formats = crate::locale::current();
        let Some(day) = self.days.get(self.open) else {
            return;
        };
        for (i, slot) in day.slots().iter().enumerate() {
            let key = TIMES + i;
            if !self.controls.has(key) {
                continue;
            }
            let r = self.controls.rect(key);
            let look = self.controls.look(self.id, key, ctx);
            let round = CornerRadii::all(t.radii.control());
            let on = !slot.full && self.chosen == Some((day.date, slot.minute));
            let waits = slot.full && self.is_waiting(day.date, slot.minute);
            let (ink, quiet) = match () {
                () if on => (p.accent_text, p.accent_text),
                () if slot.full => (p.muted, p.muted),
                () => (p.text, p.muted),
            };
            if on {
                c.fill_rounded_rect(r, round, p.accent);
            } else if slot.full {
                let rest = p.surface_sunken;
                let fill = if self.waiting.is_some() {
                    plate(look, rest, t)
                } else {
                    rest
                };
                c.fill_rounded_rect(r, round, fill);
            } else {
                c.fill_rounded_rect(r, round, plate(look, p.surface, t));
                c.stroke_rounded_rect(r, round, t.border_width(), p.control_border(look.hover));
            }
            if waits {
                c.stroke_rounded_rect(r, round, t.focus_width * 0.75, p.accent);
            }
            ring(c, r, round, look, t);
            let words = formats.minutes(slot.minute);
            let size = t.type_scale.copy;
            let weight = if on {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            let high = font::line_height(size);
            let both = if slot.text.is_empty() {
                high
            } else {
                high + font::line_height(t.type_scale.label)
            };
            let line = Rect::new(r.x, r.center().y - both * 0.5, r.width, high);
            let wide = font::measure_text(&words, size, weight).width;
            // Somebody waits for it: a bell beside the time.
            let bell = if waits { s.s3 + s.s1 } else { 0. };
            let words_at = Rect {
                x: line.x + bell,
                width: line.width - bell,
                ..line
            };
            line_label(c, words_at, &words, size, weight, ink, true);
            if waits {
                let x = words_at.center().x - wide * 0.5 - s.s1 - s.s3;
                let at = Rect::new(x, line.center().y - s.s1_5, s.s3, s.s3);
                draw_icon(c, at, IconName::Bell, t.focus_width * 0.6, p.accent_ink);
            } else if slot.full {
                let o = line.center();
                let (a, b) = (
                    Point::new(o.x - wide * 0.5 - s.s0_5, o.y + 0.5),
                    Point::new(o.x + wide * 0.5 + s.s0_5, o.y + 0.5),
                );
                c.draw_line(a, b, t.border_width().max(1.), p.muted);
            }
            if !slot.text.is_empty() {
                let size = t.type_scale.label;
                let at = Rect::new(r.x, line.bottom(), r.width, font::line_height(size));
                line_label(c, at, &slot.text, size, FontWeight::Regular, quiet, true);
            }
        }
    }
}
