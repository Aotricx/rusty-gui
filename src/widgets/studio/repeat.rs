use super::*;
const UNITS: [&str; 5] = ["Never", "Daily", "Weekly", "Monthly", "Yearly"];
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
/// Repeat a dated event by an interval, optionally picking specific weekdays.
/// The app supplies the event's start date and calculates occurrences.
pub struct RepeatEditor {
    shell: Shell,
    unit: usize,
    every: u32,
    days: [bool; 7],
    changed: bool,
}
impl Default for RepeatEditor {
    fn default() -> Self {
        Self::new()
    }
}
impl RepeatEditor {
    /// Start with a one-time event.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shell: Shell::new(),
            unit: 0,
            every: 1,
            days: [true, false, false, false, false, false, false],
            changed: false,
        }
    }
    /// Initial interval in whole units. Zero becomes one.
    #[must_use]
    pub fn with_interval(mut self, every: u32) -> Self {
        self.every = every.max(1);
        self
    }
    /// Set a weekly schedule with Monday at zero. An empty selection turns repetition off.
    #[must_use]
    pub fn with_weekdays(mut self, days: impl IntoIterator<Item = usize>) -> Self {
        self.days.fill(false);
        for day in days {
            if let Some(d) = self.days.get_mut(day) {
                *d = true;
            }
        }
        if self.days.contains(&true) {
            self.unit = 2;
        } else {
            self.unit = 0;
            self.days[0] = true;
        }
        self
    }
    /// Frequency, independent of the interval.
    #[must_use]
    pub fn frequency(&self) -> &'static str {
        UNITS[self.unit]
    }
    /// Set the unit (Never, Daily, Weekly, Monthly or Yearly), retaining weekly selections.
    #[must_use]
    pub fn with_frequency(mut self, unit: &str) -> Self {
        if let Some(i) = UNITS.iter().position(|s| s.eq_ignore_ascii_case(unit)) {
            self.unit = i;
        }
        self
    }
    /// Selected weekdays, Monday at zero. Inactive weekly settings survive frequency changes.
    pub fn weekdays(&self) -> impl Iterator<Item = usize> + '_ {
        (0..7).filter(|&i| self.days[i])
    }
    /// Interval in the selected unit.
    #[must_use]
    pub fn interval(&self) -> u32 {
        self.every
    }
    /// Whether the person edited the schedule.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// A readable English description.
    #[must_use]
    pub fn summary(&self) -> String {
        if self.unit == 0 {
            return "Does not repeat".into();
        }
        let unit = ["", "day", "week", "month", "year"][self.unit];
        let mut text = if self.every == 1 {
            format!("Every {unit}")
        } else {
            format!("Every {} {unit}s", self.every)
        };
        if self.unit == 2 {
            let days = self.weekdays().map(|i| DAYS[i]).collect::<Vec<_>>();
            if let Some((last, others)) = days.split_last() {
                text.push_str(" on ");
                if !others.is_empty() {
                    text.push_str(&others.join(", "));
                    text.push_str(" and ");
                }
                text.push_str(last);
            }
        }
        text
    }
}
impl Model for RepeatEditor {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "RepeatEditor"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named(self.summary())
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let x = o.x + m.pad;
        let mut y = o.y + m.pad;
        let width = (w - 2. * m.pad).max(0.);

        d.strong(
            Rect::new(x, y, width, m.row),
            "Repeat",
            t.type_scale.heading,
            p.text,
        );
        y += m.row + s.s1;
        let label = self.summary();
        let h = d.para(x, y, width, &label, m.copy, p.text);
        d.stop(
            Stop::new(20, Rect::new(x, y, width, h), label)
                .passive(AccessRole::Status)
                .semantics(Semantics::new(AccessRole::Status).live(crate::LivePoliteness::Polite)),
        );
        y += h + s.s4;
        let gap = s.touch_gap;
        let min = UNITS
            .iter()
            .map(|n| crate::widgets::agent::common::text_width(n, m.copy) + s.s5)
            .fold(m.row, f32::max);
        let capacity = (((width + gap) / (min + gap)) as usize).clamp(1, 5);
        let cols = 5usize.div_ceil(5usize.div_ceil(capacity));
        let pitch = (width + gap) / cols as f32;
        for (i, name) in UNITS.iter().enumerate() {
            if i > 0 && i % cols == 0 {
                y += m.row + gap;
            }
            let on = i == self.unit;
            d.stop(
                Stop::new(
                    i as u64,
                    Rect::new(x + pitch * (i % cols) as f32, y, pitch - gap, m.row),
                    *name,
                )
                .chrome(Chrome::Choice(on))
                .semantics(Semantics::new(AccessRole::Radio).checked(on))
                .arrow(),
            );
        }
        y += m.row;
        if self.unit != 0 {
            y += s.s4;
            let side = t.control_heights.touch;
            for (i, title, icon) in [
                (5, "Decrease interval", crate::IconName::Minus),
                (6, "Increase interval", crate::IconName::Plus),
            ] {
                let left = if i == 5 { x } else { x + width - side };
                let r = Rect::new(left, y, side, m.row);
                d.rect(r, t.radii.control(), Some(p.surface_sunken), None);
                d.stop(
                    Stop::new(i, r, title)
                        .chrome(Chrome::Icon(icon))
                        .disabled(if i == 5 {
                            self.every == 1
                        } else {
                            self.every == u32::MAX
                        }),
                );
            }
            let suffix = if self.every == 1 { "" } else { "s" };
            let unit = ["", "day", "week", "month", "year"][self.unit];
            d.text_center(
                Rect::new(x + side, y, width - side * 2., m.row),
                &format!("{} {unit}{suffix}", self.every),
                m.copy,
                p.text,
            );
            y += m.row;
        }
        if self.unit == 2 {
            y += s.s4;
            let min_day = DAYS
                .iter()
                .map(|n| crate::widgets::agent::common::text_width(&n[..3], m.copy) + s.s4)
                .fold(t.control_heights.touch, f32::max);
            let capacity = (((width + gap) / (min_day + gap)) as usize).clamp(1, 7);
            let cols = 7usize.div_ceil(7usize.div_ceil(capacity));
            let pitch = (width + gap) / cols as f32;
            for (i, name) in DAYS.iter().enumerate() {
                if i > 0 && i % cols == 0 {
                    y += m.row + gap;
                }
                let on = self.days[i];
                d.stop(
                    Stop::new(
                        7 + i as u64,
                        Rect::new(x + (i % cols) as f32 * pitch, y, pitch - gap, m.row),
                        *name,
                    )
                    .labelled(&name[..3])
                    .chrome(Chrome::Choice(on))
                    .semantics(Semantics::new(AccessRole::Checkbox).checked(on))
                    .disabled(on && self.weekdays().count() == 1)
                    .arrow(),
                );
            }
            y += m.row;
        }

        d.height = y - o.y + m.pad;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            0..=4 if key as usize != self.unit => self.unit = key as usize,
            5 => self.every = self.every.saturating_sub(1).max(1),
            6 => self.every = self.every.saturating_add(1),
            7..=13 => {
                let i = key as usize - 7;
                self.days[i] = !self.days[i];
            }
            _ => return EventResponse::IGNORED,
        }
        self.changed = true;
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(RepeatEditor);
