//! What to take today: a capsule with a piece for each dose.
use super::home_parts::{Act, Controls, Deed, Look, card_access, card_methods, ink_on, text, well};
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon, glance_color, reading};
use crate::widgets::data_viz::Fill;
use crate::{AccessAction, font, prelude::*, untrusted::display_text};

const CAPSULE: usize = 0;
const TIME: usize = 1;
const DETAIL: usize = 2;
const TAKE: usize = 3;
const ROW: usize = 10;
/// As many as fit below the capsule.
const ROWS: usize = 4;
/// A second press on the same control within this time is a habit or a shaking hand, and does
/// nothing. In milliseconds.
const DOUBLE: f32 = 500.;
/// How long a dose that was just marked stays with the button to undo it, in milliseconds.
const UNDO: f32 = 5000.;
/// The same with the keyboard on the card.
const UNDO_KEYS: f32 = 20_000.;

/// Something to take at a time of the day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MedicineDose {
    /// Minutes after midnight.
    pub time: u16,
    /// "Vitamin D".
    pub name: String,
    /// "1 tablet". May be empty.
    pub amount: String,
    /// Whether it was taken.
    pub taken: bool,
}
impl MedicineDose {
    /// A dose that was not taken yet, `time` minutes after midnight.
    #[must_use]
    pub fn new(time: u16, name: impl Into<String>, amount: impl Into<String>) -> Self {
        Self {
            time: time % 1440,
            name: name.into(),
            amount: amount.into(),
            taken: false,
        }
    }
    /// Says whether it was taken.
    #[must_use]
    pub fn with_taken(mut self, taken: bool) -> Self {
        self.taken = taken;
        self
    }
}

/// The words of [`DosesToday`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoseWords {
    /// Spoken name of the card.
    pub name: String,
    /// Before the name of a dose whose time has come.
    pub due: String,
    /// On the button that says a dose was taken.
    pub take: String,
    /// On the button right after that.
    pub undo: String,
    /// Said about a dose that was taken.
    pub taken: String,
    /// Shown when nothing is left. `{all}` stands for the number of doses.
    pub done: String,
    /// `{taken}` and `{all}` stand for the numbers.
    pub count: String,
    /// Shown on a day without doses.
    pub none: String,
    /// Said without a reading.
    pub no_reading: String,
}
impl Default for DoseWords {
    fn default() -> Self {
        Self {
            name: "Medicines".into(),
            due: "Due".into(),
            take: "Mark taken".into(),
            undo: "Undo".into(),
            taken: "Taken".into(),
            done: "All {all} taken".into(),
            count: "{taken} of {all} taken".into(),
            none: "Nothing today".into(),
            no_reading: "No reading".into(),
        }
    }
}

/// The doses of a day in three sizes: when the next one is due, the same with a button to say that
/// it was taken, or with a list to say it of each.
///
/// The card shows the list of the app and counts. It gives no advice, and a dose whose time is over
/// is simply due.
///
/// ```
/// use rusty_gui::{MedicineDose, DosesToday};
/// let day = DosesToday::new([
///     MedicineDose::new(8 * 60, "Vitamin D", "1 tablet").with_taken(true),
///     MedicineDose::new(20 * 60, "Magnesium", "2 capsules"),
/// ])
/// .with_now(9 * 60);
/// assert_eq!(day.next(), Some(1));
/// ```
pub struct DosesToday {
    id: WidgetId,
    card: GlanceCard,
    words: DoseWords,
    doses: Vec<MedicineDose>,
    fills: Vec<Fill>,
    now: Option<u16>,
    controls: Controls,
    changed: Option<(usize, bool)>,
    /// The dose that was just marked, and for how long.
    fresh: Option<(usize, f32)>,
    /// The control that was just pressed or changed its meaning, and for how long.
    settling: Option<(usize, f32)>,
}
impl DosesToday {
    card_methods!();
    /// The doses of today. They are shown in the order of their times.
    #[must_use]
    pub fn new(doses: impl IntoIterator<Item = MedicineDose>) -> Self {
        let mut doses: Vec<_> = doses.into_iter().collect();
        doses.sort_by_key(|d| d.time);
        let fill = |d: &MedicineDose| Fill::new(f32::from(u8::from(d.taken)));
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: DoseWords::default(),
            fills: doses.iter().map(fill).collect(),
            doses,
            now: None,
            controls: Controls::default(),
            changed: None,
            fresh: None,
            settling: None,
        }
    }
    /// The time of the day in minutes, from which a dose is due.
    #[must_use]
    pub fn with_now(mut self, minutes: u16) -> Self {
        self.set_now(minutes);
        self
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: DoseWords) -> Self {
        self.words = words;
        self
    }
    /// The time of the day in minutes. The card has no clock of its own.
    pub fn set_now(&mut self, minutes: u16) {
        self.now = Some(minutes);
    }
    /// The doses in their order.
    #[must_use]
    pub fn doses(&self) -> &[MedicineDose] {
        &self.doses
    }
    /// Says of the dose at `index` whether it was taken.
    pub fn set_taken(&mut self, index: usize, taken: bool) {
        if let (Some(dose), Some(fill)) = (self.doses.get_mut(index), self.fills.get_mut(index)) {
            dose.taken = taken;
            fill.target = f32::from(u8::from(taken));
        }
        if self.fresh.is_some_and(|(i, _)| i == index) {
            self.fresh = None;
        }
    }
    /// The first dose that was not taken.
    #[must_use]
    pub fn next(&self) -> Option<usize> {
        self.doses.iter().position(|d| !d.taken)
    }
    /// The dose a person changed since the last call, and whether it was taken now.
    pub fn take_changed(&mut self) -> Option<(usize, bool)> {
        self.changed.take()
    }

    fn known(&self) -> bool {
        self.card.state().has_value() && !self.doses.is_empty()
    }
    fn is_due(&self, dose: &MedicineDose) -> bool {
        !dose.taken && self.now.is_some_and(|now| now >= dose.time)
    }
    fn taken(&self) -> usize {
        self.doses.iter().filter(|d| d.taken).count()
    }
    /// The dose the words are about, and whether it was just marked.
    fn subject(&self) -> Option<(usize, bool)> {
        let small = self.card.size() == GlanceSize::Small;
        match self.fresh.filter(|(i, _)| !small && *i < self.doses.len()) {
            Some((i, _)) => Some((i, true)),
            None => self.next().map(|i| (i, false)),
        }
    }
    fn act(&mut self, act: Act) {
        let Act::Press(key) = act else { return };
        if self.settling.is_some_and(|(just, _)| just == key) {
            return;
        }
        let index = if key == TAKE {
            self.subject().map(|(i, _)| i)
        } else {
            key.checked_sub(ROW)
        };
        let Some(dose) = index.and_then(|i| self.doses.get(i)) else {
            return;
        };
        let (index, taken) = (index.unwrap_or(0), !dose.taken);
        self.set_taken(index, taken);
        self.fresh = (key == TAKE && taken).then_some((index, 0.));
        self.settling = Some((key, 0.));
        self.changed = Some((index, taken));
    }
    fn color(&self, t: &Theme) -> Color {
        let color = glance_color(t, 6).mix(glance_color(t, 0), 0.45);
        self.card.state().tint(color, t)
    }
    /// The color of what was not taken.
    fn pale(&self, t: &Theme) -> Color {
        let dark = t.mode == ThemeMode::Dark;
        let soft = if dark { 0.24 } else { 0.14 };
        t.palette.surface.mix(self.color(t), soft)
    }
    /// The doses in the list: around the next one, when not all of them fit.
    fn listed(&self) -> std::ops::Range<usize> {
        let count = self.doses.len();
        let from = self.next().unwrap_or(count).saturating_sub(1);
        let from = from.min(count.saturating_sub(ROWS));
        from..(from + ROWS).min(count)
    }
    /// Name and amount: "Vitamin D · 1 tablet".
    fn about(&self, dose: &MedicineDose) -> String {
        if dose.amount.is_empty() {
            dose.name.clone()
        } else {
            format!("{} \u{b7} {}", dose.name, dose.amount)
        }
    }
    fn count(&self) -> String {
        let all = self.doses.len().to_string();
        if self.next().is_none() {
            return self.words.done.replace("{all}", &all);
        }
        let text = self.words.count.replace("{all}", &all);
        text.replace("{taken}", &self.taken().to_string())
    }
    fn description(&self) -> String {
        let mut parts = Vec::new();
        parts.extend(self.card.state().words().map(str::to_owned));
        if !self.card.state().has_value() {
            parts.push(self.words.no_reading.clone());
        } else if self.doses.is_empty() {
            parts.push(self.words.none.clone());
        } else {
            if let Some((i, fresh)) = self.subject() {
                let dose = &self.doses[i];
                let time = crate::locale::current().minutes(dose.time);
                parts.push(format!("{time} {}", self.about(dose)));
                if fresh {
                    parts.push(self.words.taken.clone());
                } else if self.is_due(dose) {
                    parts.push(self.words.due.clone());
                }
            }
            parts.push(self.count());
        }
        display_text(&parts.join(", ")).into_owned()
    }

    fn pill_words(&self, fresh: bool) -> &str {
        if fresh {
            &self.words.undo
        } else {
            &self.words.take
        }
    }
    fn paint_capsule(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (s, p) = (t.spacing, &t.palette);
        let color = self.color(t);
        let pale = self.pale(t);
        let round = r.height * 0.5;
        if !self.known() {
            // An empty capsule with a dashed look: nobody knows what is inside.
            c.stroke_rounded_rect(
                r,
                CornerRadii::all(round),
                t.border_width(),
                p.border_strong,
            );
            return;
        }
        let count = self.doses.len();
        let gap = s.s0_5.min(r.width / count as f32 * 0.2);
        let wide = (r.width - gap * (count as f32 - 1.)) / count as f32;
        let next = self.next();
        let formats = crate::locale::current();
        for (i, dose) in self.doses.iter().enumerate() {
            let piece = Rect::new(r.x + (wide + gap) * i as f32, r.y, wide, r.height);
            let inner = s.s1.min(wide * 0.3);
            let (first, last) = (i == 0, i + 1 == count);
            let left = if first { round.min(wide) } else { inner };
            let right = if last { round.min(wide) } else { inner };
            let corners = CornerRadii {
                top_left: left,
                bottom_left: left,
                top_right: right,
                bottom_right: right,
            };
            let full = self.fills[i].value(t);
            c.fill_rounded_rect(piece, corners, pale.mix(color, full));
            let middle = piece.center();
            if full > 0.5 {
                let side = (r.height * 0.46).min(wide * 0.8);
                let icon = Rect::new(middle.x - side * 0.5, middle.y - side * 0.5, side, side);
                let ink = ink_on(color, t);
                draw_icon(c, icon, IconName::Check, t.input_border_width() * 1.3, ink);
                continue;
            }
            let on = next == Some(i);
            if on {
                let line = t.focus_width;
                c.stroke_rounded_rect(piece, corners, line, color);
            }
            let size = t.type_scale.meta;
            let words = formats.minutes(dose.time);
            let weight = if on {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            let ink = if on { p.text } else { p.muted.mix(p.text, 0.3) };
            if font::measure_text(&words, size, weight).width + s.s2 <= wide {
                text(c, t, piece, &words, (size, weight), ink, 0.5);
            } else {
                let radius = (r.height * 0.08).max(s.s0_5);
                c.fill_circle(middle, radius, if on { color } else { ink });
            }
        }
    }

    fn paint_words(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (p, a) = (&t.palette, t.type_scale);
        let small = self.card.size() == GlanceSize::Small;
        let r = self.card.drawn(TIME);
        let ink = self.card.state().ink(t);
        let quiet = ink.mix(p.muted, 0.6);
        let row = self.card.drawn(DETAIL);
        let size = if small { a.meta } else { a.copy };
        let subject = self.subject().filter(|_| self.known());
        let Some((dose, fresh)) = subject.map(|(i, fresh)| (&self.doses[i], fresh)) else {
            if self.known() {
                // Everything was taken: a word takes the place of the time.
                let high = r.height * 0.62;
                let r = Rect::new(r.x, r.bottom() - high, r.width, high);
                reading::figure(c, r, &self.words.taken, "", ink, t);
                self.card
                    .paint_detail(c, row, &self.count(), size, p.muted, t);
            } else {
                reading::figure(c, r, "\u{2013}", "", ink, t);
                self.card
                    .paint_detail(c, row, &self.words.none, size, p.muted, t);
            }
            return;
        };
        let time = crate::locale::current().minutes(dose.time);
        // "1:00 PM" has its half of the day in small.
        let (number, half) = time
            .split_once([' ', '\u{202f}', '\u{a0}'])
            .unwrap_or((&time, ""));
        reading::figures(c, r, &[(number, half)], [ink, quiet], t);
        let about = if small {
            dose.name.clone()
        } else {
            self.about(dose)
        };
        if !(self.is_due(dose) || fresh) || !self.card.state().is_live() {
            self.card.paint_detail(c, row, &about, size, p.muted, t);
            return;
        }
        // What is due says so in a small field of the color, in front of the name. What was just
        // marked has a paler one.
        let word = if fresh {
            &self.words.taken
        } else {
            &self.words.due
        };
        let bold = FontWeight::SemiBold;
        let wide = font::measure_text(word, a.meta, bold).width + t.spacing.s1_5 * 2.;
        let high = font::line_height(a.meta);
        let field = Rect::new(row.x, row.center().y - high * 0.5, wide, high);
        let color = self.color(t);
        let (ground, ink) = if fresh {
            (self.pale(t), p.text)
        } else {
            (color, ink_on(color, t))
        };
        c.fill_rounded_rect(field, CornerRadii::all(t.radii.xs), ground);
        text(c, t, field, word, (a.meta, bold), ink, 0.5);
        let left = field.right() + t.spacing.s1_5;
        let rest = Rect::new(left, row.y, row.right() - left, row.height);
        text(c, t, rest, &about, (size, FontWeight::Regular), p.muted, 0.);
    }

    fn paint_list(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, shown: f32) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let show = |ink: Color| p.surface.mix(ink, shown);
        let color = self.color(t);
        let formats = crate::locale::current();
        for i in self.listed() {
            let (r, dose) = (self.controls.rect(ROW + i), &self.doses[i]);
            if r.is_empty() {
                continue;
            }
            let look = self.controls.look(self.id, ROW + i, ctx);
            let plate = Rect::new(r.x - s.s2, r.y, r.width + s.s4, r.height);
            let corners = CornerRadii::all(t.radii.md);
            let fill = match look {
                Look { press: true, .. } => Some(p.press),
                Look { hover: true, .. } => Some(p.hover),
                _ => None,
            };
            if let Some(fill) = fill {
                c.fill_rounded_rect(plate, corners, show(fill));
            }
            let (line, small) = (font::line_height(a.copy), font::line_height(a.meta));
            let top = r.center().y - (line + small) * 0.5;
            let side = s.s6;
            let wide = r.width - side - s.s3;
            let ink = if dose.taken { p.muted } else { p.text };
            let name = Rect::new(r.x, top, wide, line);
            text(
                c,
                t,
                name,
                &dose.name,
                (a.copy, FontWeight::Medium),
                show(ink),
                0.,
            );
            let time = formats.minutes(dose.time);
            let about = if dose.amount.is_empty() {
                time
            } else {
                format!("{time} \u{b7} {}", dose.amount)
            };
            let below = Rect::new(r.x, top + line, wide, small);
            text(
                c,
                t,
                below,
                &about,
                (a.meta, FontWeight::Regular),
                show(p.muted),
                0.,
            );
            // The mark: an empty circle that fills with a check.
            let center = Point::new(r.right() - side * 0.5, r.center().y);
            let full = self.fills[i].value(t);
            let mark = Rect::new(center.x - side * 0.5, center.y - side * 0.5, side, side);
            let round = CornerRadii::all(side * 0.5);
            let edge = p
                .border_strong
                .mix(color, full.max(f32::from(u8::from(self.is_due(dose)))));
            c.stroke_rounded_rect(mark, round, t.input_border_width(), show(edge));
            if full > 0. {
                c.fill_circle(center, side * 0.5 * full, show(color));
            }
            if full > 0.5 {
                let r = mark.inset(Insets::all(side * 0.22));
                let ink = show(ink_on(color, t));
                draw_icon(c, r, IconName::Check, t.input_border_width() * 1.2, ink);
            }
            if look.focus {
                c.draw_focus_ring(plate, corners, t.focus_width, -t.focus_width, p.focus);
            }
        }
    }
}

impl Widget for DosesToday {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving()
            || self.fresh.is_some()
            || self.settling.is_some()
            || self.fills.iter().any(Fill::pending)
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let small = size == GlanceSize::Small;
        let area = self.card.content(t);
        let usable = self.usable() && self.known();
        let button = t.control_heights.touch;
        self.controls.start();
        let high = reading::height(size, t);
        let detail = font::line_height(if small { a.meta } else { a.copy });
        let deep = if small { s.s8 + s.s4 } else { button };
        let capsule = Rect::new(area.x, area.y, area.width, deep);
        self.card.part(CAPSULE, capsule, ctx);
        let top = if size == GlanceSize::Large {
            capsule.bottom() + s.s2
        } else {
            area.bottom() - high - detail
        };
        let mut wide = area.width;
        let subject = self.subject().filter(|_| !small && self.known());
        if let Some((i, fresh)) = subject {
            let words = self.pill_words(fresh);
            let long = reading::pill_width(words, t);
            let y = top + (high + detail - button) * 0.5;
            let place = Rect::new(area.right() - long, y, long, button);
            let name = format!("{words}: {}", self.doses[i].name);
            let name = display_text(&name).into_owned();
            self.controls.add(TAKE, place, name, Deed::Press, usable);
            wide -= long + s.s3;
        }
        self.card
            .part(TIME, Rect::new(area.x, top, wide, high), ctx);
        let line = Rect::new(area.x, top + high, wide, detail);
        self.card.part(DETAIL, line, ctx);
        if size == GlanceSize::Large && self.known() {
            let from = line.bottom() + s.s2;
            let step = ((area.bottom() + s.s1 - from) / ROWS as f32).max(button);
            let formats = crate::locale::current();
            for (row, i) in self.listed().enumerate() {
                let dose = &self.doses[i];
                let place = Rect::new(area.x, from + step * row as f32, area.width, step);
                let time = formats.minutes(dose.time);
                let name = format!("{time} {}", self.about(dose));
                let name = display_text(&name).into_owned();
                let deed = Deed::Toggle(dose.taken);
                self.controls.add(ROW + i, place, name, deed, usable);
            }
        }
        let name = display_text(&self.words.name).into_owned();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(self.description()),
            )
            .with_contrast(t.palette.muted, t.palette.surface, true)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.card.bounds();
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(r, t));
        self.paint_words(c, t);
        self.paint_capsule(c, self.card.drawn(CAPSULE), t);
        let r = self.controls.rect(TAKE);
        if !r.is_empty() {
            let look = self.controls.look(self.id, TAKE, ctx);
            let on = self.controls.enabled(TAKE);
            let fresh = self.subject().is_some_and(|(_, fresh)| fresh);
            let words = (None, self.pill_words(fresh));
            reading::pill(c, r, words, (look, on), (well(t), 1.), t);
        }
        if self.card.size() == GlanceSize::Large && self.known() {
            let late = ((self.seen(t) - 0.4) / 0.6).max(0.);
            self.paint_list(c, ctx, late);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
            if let Some((_, age)) = &mut self.settling {
                *age += dt_ms.max(0.);
                if *age >= DOUBLE {
                    self.settling = None;
                }
            }
            if let Some((_, age)) = &mut self.fresh {
                *age += dt_ms.max(0.);
                let keys = ctx.is_focus_visible(self.id);
                if *age > if keys { UNDO_KEYS } else { UNDO } {
                    self.fresh = None;
                    // Whoever wanted to undo at the last moment does not mark the next dose.
                    self.settling = Some((TAKE, 0.));
                    response.needs_repaint = true;
                }
            }
            response.request_tick |= self.wants_tick();
        }
        for fill in &mut self.fills {
            response = response.merge(fill.tick(e, ctx));
        }
        response
    }
    card_access!();
}
