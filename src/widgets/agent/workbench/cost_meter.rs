//! [`CostMeter`]: spend against a limit, with where it is heading.
use super::super::common::{Chrome, Doc, Metrics, Model, Shell, Stop, metrics, model_widget};
use super::{bar, button_width, dashes, one_line, status_line, target_gap, width_of};
use crate::{
    AccessActionKind, AccessRole, Canvas, CornerRadii, Event, EventResponse, FontWeight, IconName,
    Key, MouseButton, Point, Rect, Semantics, Theme, UiContext, font, theme_presets::data_color,
    widgets::ButtonVariant,
};
use std::{
    collections::VecDeque,
    sync::{Arc, OnceLock},
};

/// Longest period in days.
const MAX_DAYS: usize = 366;
/// The forecast repeats the average of this many last days.
const RECENT: usize = 7;
/// Parts listed; the rest is added up.
const MAX_PARTS: usize = 6;
/// Amounts beyond this are not money any more.
const MOST: f64 = 1e12;

const STATUS: u64 = 1;
const CHART: u64 = 2;
const LIMIT: u64 = 3;
const HARD: u64 = 4;
const TOTAL: u64 = 5;
const PART: u64 = 100;

/// Where the spending of a [`CostMeter`] is heading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CostOutlook {
    /// Nothing was spent yet, or there is no limit to compare with.
    Unknown,
    /// The period ends below the limit.
    OnTrack {
        /// Spend expected at the end of the period.
        expected: f64,
    },
    /// The limit is reached before the period ends.
    WillPass {
        /// Spend expected at the end of the period.
        expected: f64,
        /// Days from the last known one until the limit is reached.
        in_days: usize,
    },
    /// The limit is already passed.
    Over {
        /// Amount above the limit.
        by: f64,
    },
}

/// Something a [`CostMeter`] asks the application to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostEvent {
    /// The person wants another limit.
    ChangeLimit,
    /// Whether work stops when the limit is reached.
    StopAtLimit(bool),
}

/// Spend in a period against its limit.
///
/// The line grows day by day toward the limit. From the last known day on it continues dashed,
/// at the pace of the last seven days, inside a band that widens with how uneven those days
/// were. A sentence says the outcome and the date. Left and Right read the chart day by day.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut meter = CostMeter::new("Spend in June", 100.0)
///     .with_days(vec![4.0, 6.0, 5.0], 30)
///     .with_part("Atlas Large", 12.5)
///     .with_part("Search", 2.5);
/// assert!(matches!(meter.outlook(), CostOutlook::WillPass { in_days: 17, .. }));
/// if meter.take_event() == Some(CostEvent::ChangeLimit) {
///     meter.set_limit(200.0);
/// }
/// ```
#[derive(Debug)]
pub struct CostMeter {
    shell: Shell,
    title: String,
    currency: String,
    limit: f64,
    days: Vec<f64>,
    period: usize,
    labels: Vec<String>,
    parts: Vec<(String, f64)>,
    grouped: OnceLock<Vec<(String, f64)>>,
    totals: Arc<[(f64, f64)]>,
    hard: bool,
    day: Option<usize>,
    dragging: bool,
    plot: Rect,
    events: VecDeque<CostEvent>,
}

/// A real, positive amount.
fn money(v: f64) -> f64 {
    if v.is_nan() { 0. } else { v.clamp(0., MOST) }
}

impl CostMeter {
    /// Compares spending with `limit`. A limit of 0 means there is none.
    #[must_use]
    pub fn new(title: impl AsRef<str>, limit: f64) -> Self {
        Self {
            shell: Shell::new(),
            title: one_line(title.as_ref()),
            currency: "$".into(),
            limit: money(limit),
            days: Vec::new(),
            period: 0,
            labels: Vec::new(),
            parts: Vec::new(),
            grouped: OnceLock::new(),
            totals: Arc::from([]),
            hard: false,
            day: None,
            dragging: false,
            plot: Rect::ZERO,
            events: VecDeque::new(),
        }
    }
    /// The amount spent on each day so far, and how many days the period has.
    #[must_use]
    pub fn with_days(mut self, spent: Vec<f64>, period: usize) -> Self {
        self.set_days(spent, period);
        self
    }
    /// Replaces the daily amounts. The day being read stays.
    pub fn set_days(&mut self, spent: Vec<f64>, period: usize) {
        self.days = spent.into_iter().take(MAX_DAYS).map(money).collect();
        self.period = period.clamp(self.days.len(), MAX_DAYS);
        // Accumulate once in day order. Scrubbing changes just the marker and reading.
        let (pace, spread) = self.pace();
        let mut spent = 0.;
        self.totals = (0..self.period)
            .map(|i| {
                if let Some(day) = self.days.get(i) {
                    spent += day;
                    (spent, 0.)
                } else {
                    let ahead = (i + 1 - self.days.len()) as f64;
                    (spent + pace * ahead, spread * ahead.sqrt())
                }
            })
            .collect();
        // Someone who reads a day keeps it while new amounts come in.
        let last = self.period.checked_sub(1);
        self.day = self.day.and_then(|d| Some(d.min(last?)));
    }
    /// Names of the days in the period. Without them days are counted.
    #[must_use]
    pub fn with_day_labels(mut self, labels: Vec<String>) -> Self {
        self.labels = labels.iter().take(MAX_DAYS).map(|l| one_line(l)).collect();
        self
    }
    /// Puts another currency sign in front of amounts.
    #[must_use]
    pub fn with_currency(mut self, sign: impl AsRef<str>) -> Self {
        self.currency = one_line(sign.as_ref());
        self
    }
    /// Adds what a model or a tool cost.
    #[must_use]
    pub fn with_part(mut self, name: impl AsRef<str>, spent: f64) -> Self {
        self.grouped.take();
        self.parts.push((one_line(name.as_ref()), money(spent)));
        self
    }
    /// Says whether work stops at the limit.
    #[must_use]
    pub fn with_stop_at_limit(mut self, stop: bool) -> Self {
        self.hard = stop;
        self
    }
    /// Changes the limit.
    pub fn set_limit(&mut self, limit: f64) {
        self.limit = money(limit);
    }
    /// Spend so far.
    #[must_use]
    pub fn spent(&self) -> f64 {
        // An empty sum of floats is -0, which would be written with its sign.
        self.days
            .len()
            .checked_sub(1)
            .map_or(0., |i| self.totals[i].0 + 0.)
    }
    /// Whether work stops at the limit.
    #[must_use]
    pub fn stops_at_limit(&self) -> bool {
        self.hard
    }
    /// The day the chart reads out, counted from 0.
    #[must_use]
    pub fn day(&self) -> Option<usize> {
        if self.period == 0 {
            return None;
        }
        Some(self.day.unwrap_or(self.days.len().saturating_sub(1)))
    }
    /// Where the spending is heading.
    #[must_use]
    pub fn outlook(&self) -> CostOutlook {
        let spent = self.spent();
        if self.limit <= 0. || self.days.is_empty() {
            return CostOutlook::Unknown;
        }
        if spent > self.limit {
            return CostOutlook::Over {
                by: spent - self.limit,
            };
        }
        let (pace, _) = self.pace();
        let left = self.period - self.days.len();
        let expected = spent + pace * left as f64;
        // Rounding must not turn a hit exactly at the limit into a pass.
        if expected > self.limit * (1. + 1e-9) && pace > 0. {
            let in_days = ((self.limit - spent) / pace - 1e-9).ceil().max(1.) as usize;
            CostOutlook::WillPass { expected, in_days }
        } else {
            CostOutlook::OnTrack { expected }
        }
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<CostEvent> {
        self.events.pop_front()
    }

    /// Average and spread of the last days.
    fn pace(&self) -> (f64, f64) {
        let last = &self.days[self.days.len().saturating_sub(RECENT)..];
        if last.is_empty() {
            return (0., 0.);
        }
        let n = last.len() as f64;
        let mean = last.iter().sum::<f64>() / n;
        let var = last.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / n;
        (mean, var.sqrt())
    }
    fn label(&self, i: usize) -> String {
        match self.labels.get(i) {
            Some(l) if !l.is_empty() => l.clone(),
            _ => format!("day {}", i + 1),
        }
    }
    fn amount(&self, v: f64) -> String {
        super::money(&self.currency, v)
    }
    fn verdict(&self) -> String {
        match self.outlook() {
            CostOutlook::Unknown if self.days.is_empty() => "Nothing spent yet".into(),
            CostOutlook::Unknown => "No limit is set".into(),
            CostOutlook::OnTrack { expected } if self.period > self.days.len() => format!(
                "On track. About {} by {}",
                self.amount(expected),
                self.label(self.period - 1)
            ),
            CostOutlook::OnTrack { .. } => "Stayed within the limit".into(),
            CostOutlook::WillPass { in_days, .. } => {
                let day = (self.days.len() + in_days - 1).min(self.period - 1);
                format!("At this pace the limit is reached on {}", self.label(day))
            }
            CostOutlook::Over { by } => format!("{} over the limit", self.amount(by)),
        }
    }
    /// `Dec 9: $5.00, $29.00 so far`
    fn reading(&self) -> String {
        let Some(i) = self.day() else {
            return "No days yet".into();
        };
        let (total, _) = self.totals[i];
        match self.days.get(i) {
            Some(d) => format!(
                "{}: {}, {} so far",
                self.label(i),
                self.amount(*d),
                self.amount(total)
            ),
            None => format!("{}: about {} expected", self.label(i), self.amount(total)),
        }
    }

    fn chart(&self, d: &mut Doc, r: Rect, m: &Metrics, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let n = self.period.max(1);
        let known = self.days.len();
        let totals = Arc::clone(&self.totals);
        let top = totals
            .iter()
            .map(|(v, s)| v + s)
            .fold(self.limit, f64::max)
            .max(1e-9)
            * 1.08;
        let plot = plot_of(r, t);
        let px = move |i: f32| plot.x + plot.width * i / n as f32;
        let py = move |v: f64| plot.bottom() - plot.height * (v / top) as f32;
        let limit = self.limit;
        let picked = self.day();
        let over = matches!(self.outlook(), CostOutlook::Over { .. });
        let passes = matches!(self.outlook(), CostOutlook::WillPass { .. });
        let ink = if over { p.danger } else { data_color(t, 0) };
        let ahead = if passes { p.warning } else { ink };
        if limit > 0. {
            let text = format!("Limit {}", self.amount(limit));
            let h = font::line_height(m.label);
            // Above the line, at the end where the spending does not run through the words.
            let y = (py(limit) - h - t.spacing.s0_5).max(r.y);
            let wide = width_of(&text, m.label, FontWeight::Medium).min(plot.width);
            let crossed = |x: f32| {
                let near = |v: f64| py(v) < y + h + t.spacing.s1 && py(v) > y - t.spacing.s1;
                (1..=n).any(|i| {
                    let at = px(i as f32);
                    let before = if i > 1 { totals[i - 2].0 } else { 0. };
                    at > x
                        && px(i as f32 - 1.) < x + wide
                        && (near(before)
                            || near(totals[i - 1].0)
                            || (py(before) > y && py(totals[i - 1].0) < y))
                })
            };
            let right = plot.right() - wide;
            let x = if crossed(plot.x) && !crossed(right) {
                right
            } else {
                plot.x
            };
            d.text(Rect::new(x, y, wide, h), &text, m.label, p.muted);
        }
        d.draw(move |c, ctx| {
            let t = ctx.theme;
            let p = &t.palette;
            let hair = t.border_width();
            // The band first, one column a day, so the line stays clear.
            let mut from = match known {
                0 => (0., 0.),
                k => totals[k - 1],
            };
            for (i, to) in totals.iter().enumerate().skip(known) {
                let edge = |at: (f64, f64), side: f64| py((at.0 + at.1 * side).max(0.));
                let (x0, x1) = (px(i as f32), px(i as f32 + 1.));
                let over = [
                    Point::new(x0, edge(from, 1.)),
                    Point::new(x1, edge(*to, 1.)),
                ];
                let under = [
                    Point::new(x0, edge(from, -1.)),
                    Point::new(x1, edge(*to, -1.)),
                ];
                between(c, over, under, ahead.with_alpha(0.16));
                from = *to;
            }
            c.fill_rect(
                Rect::new(plot.x, plot.bottom(), plot.width, hair),
                p.border_strong,
            );
            if limit > 0. {
                let y = py(limit);
                let end = Point::new(plot.right(), y);
                dashes(
                    c,
                    Point::new(plot.x, y),
                    end,
                    t.input_border_width(),
                    p.text,
                    t,
                );
            }
            let mut from = Point::new(px(0.), py(0.));
            for (i, (v, _)) in totals.iter().enumerate().take(known) {
                let to = Point::new(px(i as f32 + 1.), py(*v));
                let floor = plot.bottom();
                let under = [Point::new(from.x, floor), Point::new(to.x, floor)];
                between(c, [from, to], under, ink.with_alpha(0.12));
                c.draw_line(from, to, t.focus_width, ink);
                from = to;
            }
            if n > known {
                if let Some((v, _)) = totals.last() {
                    let to = Point::new(px(n as f32), py(*v));
                    dashes(c, from, to, t.focus_width, ahead, t);
                }
            }
            if let Some(i) = picked {
                let at = Point::new(px(i as f32 + 1.), py(totals[i].0));
                let rule = Rect::new(at.x - hair * 0.5, plot.y, hair, plot.height);
                c.fill_rect(rule, p.border_strong);
                let k = t.spacing.s1_5;
                c.fill_circle(at, k, p.surface);
                c.fill_circle(
                    at,
                    k - t.focus_width * 0.5,
                    if i < known { ink } else { ahead },
                );
                if i >= known {
                    // Hollow: not spent yet.
                    c.fill_circle(at, k - t.focus_width * 1.5, p.surface);
                }
            }
        });
        let now = self.day().unwrap_or(0) as f64 + 1.;
        let mut value = Semantics::new(AccessRole::Slider)
            .with_range(now, 1., n.max(2) as f64, 1.)
            .with_actions(&[AccessActionKind::Increment, AccessActionKind::Decrement]);
        if let Some(crate::AccessValue::Number { text, .. }) = &mut value.value {
            *text = Some(self.reading());
        }
        d.stop(Stop::new(CHART, r, "Spend by day").semantics(value));
    }

    fn breakdown(&self, d: &mut Doc, x: f32, y: f32, w: f32, m: &Metrics, t: &Theme) -> f32 {
        let (s, p) = (t.spacing, &t.palette);
        let parts = self.grouped.get_or_init(|| {
            let mut order: Vec<_> = self.parts.iter().collect();
            order.sort_by(|a, b| b.1.total_cmp(&a.1));
            if order.len() <= MAX_PARTS {
                return order.into_iter().cloned().collect();
            }
            let (top, rest) = order.split_at(MAX_PARTS - 1);
            let mut shown: Vec<_> = top.iter().copied().cloned().collect();
            let sum = rest.iter().map(|r| r.1).sum();
            shown.push((format!("{} others", rest.len()), sum));
            shown
        });
        let most = parts.iter().map(|q| q.1).fold(0., f64::max).max(1e-9);
        let amounts: Vec<String> = parts.iter().map(|q| self.amount(q.1)).collect();
        let wide = |t: &String| width_of(t, m.copy, FontWeight::Medium);
        let aw = amounts.iter().map(wide).fold(0., f32::max);
        let nw = parts
            .iter()
            .map(|q| wide(&q.0))
            .fold(0., f32::max)
            .min(w * 0.4);
        let line = font::line_height(m.copy);
        let mut yy = y;
        for (k, ((name, v), amount)) in parts.iter().zip(&amounts).enumerate() {
            let shown = if name.is_empty() { "Other" } else { name };
            d.text(Rect::new(x, yy, nw, line), shown, m.copy, p.text);
            let track = Rect::new(
                x + nw + s.s3,
                yy + (line - s.s1_5) * 0.5,
                (w - nw - aw - s.s3 * 2.).max(1.),
                s.s1_5,
            );
            let share = (v / most) as f32;
            let ink = data_color(t, 0);
            d.draw(move |c, ctx| bar(c, track, share, ink, ctx.theme));
            let cell = Rect::new(x + w - aw, yy, aw, line);
            let own = wide(amount);
            d.text(
                Rect::new(cell.right() - own, yy, own, line),
                amount,
                m.copy,
                p.text,
            );
            let row = Rect::new(x, yy, w, line);
            d.stop(
                Stop::new(PART + k as u64, row, format!("{shown}: {amount}"))
                    .passive(AccessRole::ListItem),
            );
            yy += line + s.s2;
        }
        yy - s.s2 - y
    }
    fn read(&mut self, day: usize) -> EventResponse {
        self.day = Some(day.min(self.period.saturating_sub(1)));
        EventResponse::HANDLED_REPAINT
    }
    /// The day whose point is nearest to `x`.
    fn read_at(&mut self, x: f32, t: &Theme) -> EventResponse {
        let plot = plot_of(self.plot, t);
        let share = ((x - plot.x) / plot.width).clamp(0., 1.);
        let point = (share * self.period as f32).round() as usize;
        self.read(point.saturating_sub(1))
    }
}

/// The part of the chart that holds the line, with room for half a marker on the right.
fn plot_of(r: Rect, t: &Theme) -> Rect {
    let k = t.spacing.s1_5;
    Rect::new(
        r.x + k,
        r.y + k,
        (r.width - k * 2.).max(1.),
        (r.height - k * 2.).max(1.),
    )
}

/// Fills between two lines over the same stretch, in columns one or two points wide.
fn between(c: &mut Canvas<'_>, over: [Point; 2], under: [Point; 2], ink: crate::Color) {
    let (x0, x1) = (over[0].x, over[1].x);
    let n = ((x1 - x0) / 1.5).ceil().clamp(1., 64.);
    let w = (x1 - x0) / n;
    for i in 0..n as usize {
        let f = (i as f32 + 0.5) / n;
        let at = |l: [Point; 2]| l[0].y + (l[1].y - l[0].y) * f;
        let (a, b) = (at(over), at(under));
        c.fill_rect(Rect::new(x0 + i as f32 * w, a, w, (b - a).max(0.)), ink);
    }
}

impl Model for CostMeter {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "CostMeter"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(&self.title)
            .described(self.verdict())
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 14.
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;
        let (line, small) = (font::line_height(m.copy), font::line_height(m.label));
        d.text(Rect::new(x, y, iw, line), &self.title, m.copy, p.muted);
        y += line + s.s1;

        let big = t.type_scale.display;
        let spent = self.amount(self.spent());
        let sw = width_of(&spent, big, FontWeight::SemiBold).min(iw);
        let bh = font::line_height(big);
        d.strong(Rect::new(x, y, sw, bh), &spent, big, p.text);
        let of = if self.limit > 0. {
            format!("of {}", self.amount(self.limit))
        } else {
            "spent".into()
        };
        let rest = Rect::new(x + sw + s.s2, y + s.s0_5, (iw - sw - s.s2).max(0.), bh);
        d.text(rest, &of, m.copy, p.muted);
        d.stop(
            Stop::new(TOTAL, Rect::new(x, y, iw, bh), format!("{spent} {of}"))
                .passive(AccessRole::StaticText),
        );
        y += bh + s.s1;

        let (icon, ink) = match self.outlook() {
            CostOutlook::Unknown => (None, p.muted),
            CostOutlook::OnTrack { .. } => (Some(IconName::CheckCircle), p.success),
            CostOutlook::WillPass { .. } => (Some(IconName::Warning), p.warning),
            CostOutlook::Over { .. } => (Some(IconName::AlertCircle), p.danger),
        };
        let mut tx = x;
        if let Some(icon) = icon {
            let r = Rect::new(x, y + (line - m.icon) * 0.5, m.icon, m.icon);
            d.icon(r, icon, ink);
            tx = r.right() + s.s1_5;
        }
        let verdict = self.verdict();
        let vw = (x + iw - tx).max(1.);
        let vh = d.para(tx, y, vw, &verdict, m.copy, p.text);
        status_line(&mut d, STATUS, Rect::new(tx, y, vw, vh), "", ink, &m);
        if let Some(super::super::common::Cmd::Stop(stop)) = d.cmds.last_mut() {
            stop.name = verdict;
        }
        y += vh + s.s3;

        if self.period > 0 {
            let r = Rect::new(x, y, iw, s.s8 * 4.5);
            self.chart(&mut d, r, &m, ctx);
            y = r.bottom() + s.s1;
            let (a, b) = (self.label(0), self.label(self.period - 1));
            let bw = width_of(&b, m.label, FontWeight::Medium).min(iw * 0.4);
            d.text(Rect::new(x, y, iw * 0.4, small), &a, m.label, p.muted);
            d.text(Rect::new(x + iw - bw, y, bw, small), &b, m.label, p.muted);
            y += small + s.s1;
            let reading = Rect::new(x, y, iw, line);
            d.text(reading, &self.reading(), m.copy, p.text);
            y += line + s.s3;
        }
        if !self.parts.is_empty() {
            d.line(Point::new(x, y), Point::new(x + iw, y), p.border_subtle);
            y += s.s3;
            y += self.breakdown(&mut d, x, y, iw, &m, t) + s.s3;
        }
        // The switch first, then the button; they wrap on a narrow card.
        let gap = target_gap(ctx).max(s.s2);
        let toggle = "Stop at the limit";
        let track = if ctx.compact {
            Rect::new(0., 0., t.control_heights.touch, s.s6)
        } else {
            Rect::new(0., 0., s.s8, s.s4 + s.s0_5)
        };
        let tw = track.width + s.s2 + width_of(toggle, m.copy, FontWeight::Medium) + s.s2;
        let r = Rect::new(x, y, tw.min(iw), m.row);
        let on = self.hard;
        d.stop(
            Stop::new(HARD, r, toggle).semantics(Semantics::new(AccessRole::Switch).checked(on)),
        );
        d.draw(move |c, ctx| {
            let t = ctx.theme;
            let p = &t.palette;
            let track = Rect::new(
                r.x,
                r.center().y - track.height * 0.5,
                track.width,
                track.height,
            );
            let radii = CornerRadii::all(track.height * 0.5);
            let k = track.height * 0.5 - t.focus_width;
            let (fill, thumb, at) = if on {
                (p.accent, p.accent_text, track.right() - track.height * 0.5)
            } else {
                (p.surface_sunken, p.muted, track.x + track.height * 0.5)
            };
            c.fill_rounded_rect(track, radii, fill);
            if !on {
                c.stroke_rounded_rect(track, radii, t.border_width(), p.border_strong);
            }
            c.fill_circle(Point::new(at, track.center().y), k, thumb);
        });
        let lx = r.x + track.width + s.s2;
        let label = Rect::new(lx, r.y, (r.right() - lx).max(0.), r.height);
        d.text(label, toggle, m.copy, p.text);
        let change = if self.limit > 0. {
            "Change limit"
        } else {
            "Set a limit"
        };
        let bw = button_width(change, &m, ctx);
        let beside = tw + gap + bw <= iw;
        if !beside {
            y += m.row + gap;
        }
        let bx = if beside { x + iw - bw } else { x };
        d.stop(
            Stop::new(LIMIT, Rect::new(bx, y, bw, m.row), change)
                .chrome(Chrome::Button(ButtonVariant::Secondary)),
        );
        y += m.row + m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn laid_out(&mut self, doc: &Doc) {
        let chart = doc.stops().find(|s| s.key == CHART).map(|s| s.rect);
        self.plot = chart.unwrap_or(Rect::ZERO);
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        match e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.plot.contains_half_open(*pos) => {
                self.dragging = true;
                self.shell.nav.focus_on(CHART);
                let mut r = self.read_at(pos.x, ctx.theme);
                r.request_focus = true;
                Some(r)
            }
            Event::PointerMove(pos) if self.dragging => Some(self.read_at(pos.x, ctx.theme)),
            Event::PointerUp { .. } if self.dragging => {
                self.dragging = false;
                Some(EventResponse::HANDLED_REPAINT)
            }
            Event::FocusLost => {
                self.dragging = false;
                None
            }
            Event::KeyDown { key, modifiers, .. }
                if !(modifiers.alt || modifiers.ctrl || modifiers.meta) =>
            {
                if self.shell.nav.focus_key(ctx, self.shell.id) != Some(CHART) {
                    return None;
                }
                let at = self.day()?;
                Some(match key {
                    Key::ArrowLeft => self.read(at.saturating_sub(1)),
                    Key::ArrowRight => self.read(at + 1),
                    Key::Home => self.read(0),
                    Key::End => self.read(self.period),
                    _ => return None,
                })
            }
            _ => None,
        }
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            LIMIT => self.events.push_back(CostEvent::ChangeLimit),
            HARD => {
                self.hard = !self.hard;
                self.events.push_back(CostEvent::StopAtLimit(self.hard));
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
    fn adjust(&mut self, key: u64, up: bool, _ctx: &UiContext<'_>) -> EventResponse {
        match self.day() {
            Some(at) if key == CHART => self.read(if up { at + 1 } else { at.saturating_sub(1) }),
            _ => EventResponse::IGNORED,
        }
    }
}
model_widget!(CostMeter);
