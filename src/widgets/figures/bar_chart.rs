//! Bars with their names and values, one for each name or several side by side.
use super::write_number;
use crate::input::CursorIcon;
use crate::text::{TextLayout, WrapMode};
use crate::theme_presets::data_color;
use crate::widget::keyboard_action;
use crate::widgets::{Control, dialog::surface, line_label};
use crate::{
    AccessAction, AccessRole, AccessValue, Canvas, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext,
    Widget, WidgetId, WidgetRole, font,
};
use std::fmt;

/// From this many names on, upright bars leave out names that find no room instead of lying down.
const MANY: usize = 13;

/// Which way the bars of a [`BarChart`] go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarDirection {
    /// Up while every name finds room below its bar, otherwise across. More than twelve names,
    /// such as the days of a month, stay up, and some of them are left out.
    #[default]
    Auto,
    /// Up from a line at the bottom, with the names below.
    Up,
    /// Across, one below the other, with the names beside or above. The chart gets as high as its
    /// bars need, which suits long names and phones.
    Across,
}

/// One of the values that stand side by side at every name.
#[derive(Debug, Clone, PartialEq)]
struct Group {
    name: String,
    values: Vec<Option<f64>>,
}

/// How a number is written.
struct Format(Option<Box<dyn Fn(f64) -> String>>);
impl fmt::Debug for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() { "Own" } else { "Number" })
    }
}

/// Where everything stands, from the last layout.
#[derive(Debug, Default)]
struct Plan {
    across: bool,
    /// Whether lying bars have their names above them.
    over: bool,
    /// Where the chart begins, below the names of its groups.
    top: f32,
    /// The names of the groups, with the square before each.
    legend: Vec<Rect>,
    /// What the bars may fill, without names and numbers.
    plot: Rect,
    /// The room of one name with its bars, along the names.
    pitch: f32,
    /// How thick a bar is, and how far the next of its group is from it.
    bar: f32,
    step: f32,
    /// The values at the two ends of the plot.
    range: (f64, f64),
    /// Numbers beside the lines, when there is no room for one at every bar.
    ticks: Vec<(f64, String)>,
    /// The names below, each with its lines. Empty where one is left out.
    names: Vec<(Rect, Vec<String>)>,
}

/// Bars with names and values: loans of every month, sales by country, this year beside the last.
///
/// Every bar starts at zero, and one below zero goes the other way. The value stands at each bar
/// where there is room, and at lines across the chart where there is none. When the names do not
/// fit below their bars, as on a phone, the bars lie down and the chart grows as high as it needs.
/// Pointing at a bar, pressing it or the arrow keys show it in words.
///
/// ```
/// use rusty_gui::BarChart;
/// let mut loans = BarChart::new([("March", 120), ("April", 96), ("May", 143)])
///     .with_label("Loans");
/// loans.set_bars([("April", 96), ("May", 143), ("June", 151)]);
///
/// let sales = BarChart::grouped(
///     ["North", "South"],
///     [("2025", vec![12.5, -3.]), ("2026", vec![14., 2.5])],
/// )
/// .with_format(|value| format!("{value:.1} M€"));
/// assert_eq!(sales.value(1, 0), Some(-3.));
/// ```
#[derive(Debug)]
pub struct BarChart {
    control: Control,
    names: Vec<String>,
    groups: Vec<Group>,
    label: String,
    direction: BarDirection,
    format: Format,
    decimals: usize,
    hover: Option<(usize, usize)>,
    active: Option<(usize, usize)>,
    pressed: Option<(usize, usize)>,
    plan: Plan,
    stacked: bool,
    // Cumulative ends in category order. Missing categories have no drawn segments.
    ends: Vec<Option<f64>>,
}

impl BarChart {
    /// One bar for each name and its value. `f64::NAN` stands for a value that is not known.
    #[must_use]
    pub fn new<N: Into<String>, V: Into<f64>>(bars: impl IntoIterator<Item = (N, V)>) -> Self {
        let mut chart = Self {
            control: Control::new(),
            names: Vec::new(),
            groups: Vec::new(),
            label: String::new(),
            direction: BarDirection::Auto,
            format: Format(None),
            decimals: 0,
            hover: None,
            active: None,
            pressed: None,
            plan: Plan::default(),
            stacked: false,
            ends: Vec::new(),
        };
        chart.set_bars(bars);
        chart
    }

    /// Several bars side by side at each name, one of every group. A group is a name and its
    /// values in the order of `names`. The eight colors tell up to eight groups apart; two or
    /// three are easy to read.
    #[must_use]
    pub fn grouped<N: Into<String>, G: Into<String>, V: Into<f64>>(
        names: impl IntoIterator<Item = N>,
        groups: impl IntoIterator<Item = (G, Vec<V>)>,
    ) -> Self {
        let mut chart = Self::new::<String, f64>([]);
        chart.set_groups(names, groups);
        chart
    }

    /// Takes other bars. The chosen place stays while there is one.
    pub fn set_bars<N: Into<String>, V: Into<f64>>(
        &mut self,
        bars: impl IntoIterator<Item = (N, V)>,
    ) {
        let (names, values): (Vec<String>, Vec<V>) =
            bars.into_iter().map(|(n, v)| (n.into(), v)).unzip();
        self.set_groups(names, [("", values)]);
    }

    /// Takes other names and groups, as [`grouped`](Self::grouped) does.
    pub fn set_groups<N: Into<String>, G: Into<String>, V: Into<f64>>(
        &mut self,
        names: impl IntoIterator<Item = N>,
        groups: impl IntoIterator<Item = (G, Vec<V>)>,
    ) {
        self.names = names.into_iter().map(Into::into).collect();
        let known = |v: V| Some(v.into()).filter(|v| v.is_finite());
        let group = |(name, values): (G, Vec<V>)| {
            let mut values: Vec<_> = values.into_iter().map(known).collect();
            values.resize(self.names.len(), None);
            let name = name.into();
            Group { name, values }
        };
        self.groups = groups.into_iter().map(group).collect();
        self.rebuild_stacks();
        // As many digits behind the point as the values have, up to three.
        let exact = |v: f64, digits: usize| {
            let unit = 10_f64.powi(digits as i32);
            ((v * unit).round() / unit - v).abs() <= v.abs() * 1e-6
        };
        let fits = |digits: &usize| self.all().all(|v| exact(v, *digits));
        self.decimals = (0..3).find(fits).unwrap_or(3);
        let there = |at: &(usize, usize)| at.0 < self.names.len() && at.1 < self.groups.len();
        self.hover = None;
        self.active = self.active.filter(there);
    }

    /// What the chart shows, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Writes the values with `format`, such as `|v| format!("{v:.0} €")`. Without it they get a
    /// sign for every three digits and as many digits behind the point as they need.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Format(Some(Box::new(format)));
        self
    }

    /// Which way the bars go. It decides itself without this.
    #[must_use]
    pub fn with_direction(mut self, direction: BarDirection) -> Self {
        self.direction = direction;
        self
    }

    /// The value of a name in a group, both counted from 0.
    #[must_use]
    pub fn value(&self, name: usize, group: usize) -> Option<f64> {
        *self.groups.get(group)?.values.get(name)?
    }

    /// The bar that is pointed at or chosen, as its name and group.
    #[must_use]
    pub fn active(&self) -> Option<(usize, usize)> {
        self.hover.or(self.active)
    }

    /// The bar somebody pressed since the last call, as its name and group, to show what it is
    /// made of.
    pub fn take_pressed(&mut self) -> Option<(usize, usize)> {
        self.pressed.take()
    }

    /// Stacks nonnegative parts of each category. Supply successes and failures separately.
    /// A missing or negative part leaves a gap rather than implying a measured total.
    #[must_use]
    pub fn with_stacked(mut self, stacked: bool) -> Self {
        self.stacked = stacked;
        self.rebuild_stacks();
        self
    }
    fn rebuild_stacks(&mut self) {
        self.ends.clear();
        if !self.stacked {
            return;
        }
        for n in 0..self.names.len() {
            let mut sum = Some(0.);
            for group in &self.groups {
                sum = sum
                    .zip(group.values[n])
                    .and_then(|(a, b)| (b >= 0. && (a + b).is_finite()).then_some(a + b));
                self.ends.push(sum);
            }
        }
    }
    fn lanes(&self) -> f32 {
        if self.stacked {
            1.
        } else {
            self.groups.len().max(1) as f32
        }
    }
    fn total(&self, n: usize) -> Option<f64> {
        let len = self.groups.len();
        self.ends
            .get(((n + 1) * len).checked_sub(1)?)
            .copied()
            .flatten()
    }
    /// Sum of the active stack, absent for grouped mode or incomplete data.
    pub fn active_total(&self) -> Option<f64> {
        self.total(self.active()?.0)
    }
    /// The individual value under the pointer or keyboard cursor.
    pub fn active_segment(&self) -> Option<f64> {
        let (n, g) = self.active()?;
        self.value(n, g)
    }
    /// Segment rectangle from the latest layout, for a caller-owned tooltip.
    pub fn segment_bounds(&self, n: usize, g: usize) -> Option<Rect> {
        self.value(n, g)?;
        self.plan.names.get(n)?;
        if self.stacked {
            self.total(n)?;
        }
        Some(self.bar((n, g)))
    }
    fn plotted(&self) -> impl Iterator<Item = f64> + '_ {
        self.all()
            .filter(|_| !self.stacked)
            .chain((0..self.names.len()).filter_map(|n| self.total(n)))
    }
    fn category(&self, n: usize) -> String {
        let total = self
            .total(n)
            .map_or_else(|| "No total".into(), |v| self.write(v));
        format!("{} · {total}", self.names[n])
    }
    fn all(&self) -> impl Iterator<Item = f64> {
        self.groups
            .iter()
            .flat_map(|g| g.values.iter().flatten().copied())
    }

    fn write(&self, value: f64) -> String {
        match &self.format.0 {
            Some(format) => format(value),
            None => write_number(value, self.decimals, [',', '.']),
        }
    }

    fn written(&self, (name, group): (usize, usize)) -> String {
        let value = self.value(name, group);
        value.map_or_else(|| "No value".to_owned(), |v| self.write(v))
    }

    /// A bar in words: "May, 2026: 143".
    fn words(&self, at: (usize, usize)) -> String {
        if self.stacked {
            let parts = self
                .groups
                .iter()
                .enumerate()
                .map(|(g, group)| format!("{} {}", group.name, self.written((at.0, g))))
                .collect::<Vec<_>>()
                .join(", ");
            return format!("{}, {parts}", self.category(at.0));
        }
        let name = &self.names[at.0];
        let value = self.written(at);
        match self.groups[at.1].name.as_str() {
            "" => format!("{name}: {value}"),
            group => format!("{name}, {group}: {value}"),
        }
    }

    fn summary(&self) -> String {
        let places =
            (0..self.names.len()).flat_map(|n| (0..self.groups.len()).map(move |g| (n, g)));
        let known: Vec<_> = places
            .filter_map(|at| Some((at, self.value(at.0, at.1)?)))
            .collect();
        let most = known
            .iter()
            .copied()
            .reduce(|a, b| if b.1 > a.1 { b } else { a });
        let least = known
            .iter()
            .copied()
            .reduce(|a, b| if b.1 < a.1 { b } else { a });
        match (most, least) {
            (Some(most), Some(least)) if known.len() > 1 => format!(
                "{} bars. Highest: {}. Lowest: {}",
                known.len(),
                self.words(most.0),
                self.words(least.0)
            ),
            (Some(one), _) => self.words(one.0),
            _ => "No values".to_owned(),
        }
    }

    fn small(t: &Theme) -> (f32, f32) {
        (t.type_scale.label, font::line_height(t.type_scale.label))
    }

    fn wide(text: &str, t: &Theme) -> f32 {
        font::measure_text(text, t.type_scale.label, FontWeight::Regular)
            .width
            .ceil()
    }

    /// The names of the groups in lines from left to right. `None` for bars of one kind.
    fn legend(&self, width: f32, t: &Theme) -> Option<Vec<Rect>> {
        if self.groups.len() < 2 {
            return None;
        }
        let (s, row) = (t.spacing, Self::small(t).1);
        let (mut x, mut y) = (0., 0.);
        let mut found = Vec::new();
        for group in &self.groups {
            let w = (Self::wide(&group.name, t) + s.s3 + s.s1).min(width);
            if x > 0. && x + w > width {
                (x, y) = (0., y + row + s.s1);
            }
            found.push(Rect::new(x, y, w, row));
            x += w + s.s4;
        }
        Some(found)
    }

    fn legend_height(legend: Option<&Vec<Rect>>, t: &Theme) -> f32 {
        let last = legend.and_then(|l| l.last());
        last.map_or(0., |last| last.bottom() + t.spacing.s3)
    }

    /// The lines of every name when each fits into `room` without a cut word, in two lines at most.
    fn name_lines(&self, room: f32, t: &Theme) -> Option<Vec<Vec<String>>> {
        let size = Self::small(t).0;
        let lines = |name: &String| {
            if name
                .split_whitespace()
                .any(|word| Self::wide(word, t) > room)
            {
                return None;
            }
            let (weight, wrap) = (FontWeight::Regular, WrapMode::Word);
            let layout = TextLayout::layout(name, size, weight, wrap, Some(room));
            let lines = 0..layout.lines.len();
            (lines.len() < 3).then(|| lines.map(|i| layout.line_text(i).to_owned()).collect())
        };
        self.names.iter().map(lines).collect()
    }

    /// The smallest and the largest value, with zero between them or at one end.
    fn range(&self) -> (f64, f64) {
        let (low, high) = self
            .plotted()
            .fold((0., 0.), |(l, h): (f64, f64), v| (l.min(v), h.max(v)));
        if low == high { (0., 1.) } else { (low, high) }
    }

    /// How wide the numbers at the bars are: the ones above zero and the ones below.
    fn number_widths(&self, t: &Theme) -> (f32, f32) {
        self.plotted()
            .fold((0., 0.), |(above, below): (f32, f32), v| {
                let w = Self::wide(&self.write(v), t);
                if v < 0. {
                    (above, below.max(w))
                } else {
                    (above.max(w), below)
                }
            })
    }

    /// Whether lying bars have their names above them instead of beside, the width of the names
    /// beside them, how thick a bar is, and the room of a name with its bars.
    fn rows(&self, width: f32, ctx: &UiContext<'_>) -> (bool, f32, f32, f32) {
        let t = ctx.theme;
        let (s, row) = (t.spacing, Self::small(t).1);
        let names = self
            .names
            .iter()
            .map(|n| Self::wide(n, t))
            .fold(0., f32::max);
        let above = names > width * 0.36;
        let count = self.lanes();
        let bar = if count > 1. { s.s3 } else { s.s4 };
        let bars = count * (bar + s.s0_5) - s.s0_5;
        let high = if above {
            row + s.s0_5 + bars
        } else {
            bars.max(row)
        };
        let gap = if above || count > 1. { s.s3 } else { s.s2 };
        (
            above,
            if above { 0. } else { names + s.s2 },
            bar,
            high + gap,
        )
    }

    /// Whether the bars lie, in a chart of this width that is as high as it likes, or `height`.
    fn lies(&self, width: f32, height: Option<f32>, ctx: &UiContext<'_>) -> bool {
        let t = ctx.theme;
        match self.direction {
            BarDirection::Up => false,
            BarDirection::Across => true,
            BarDirection::Auto => {
                let (_, _, _, pitch) = self.rows(width, ctx);
                let high = pitch * self.names.len() as f32
                    + Self::legend_height(self.legend(width, t).as_ref(), t);
                self.names.len() < MANY
                    && height.is_none_or(|h| h + t.spacing.s3 >= high)
                    && self.scale(width, ctx).2.is_none()
            }
        }
    }

    /// How upright bars share the width: the room at the left for the numbers of the lines, those
    /// lines when the values do not fit at the bars, and the lines of the names when they fit.
    #[allow(clippy::type_complexity)]
    fn scale(
        &self,
        width: f32,
        ctx: &UiContext<'_>,
    ) -> (f32, Vec<(f64, String)>, Option<Vec<Vec<String>>>) {
        let t = ctx.theme;
        let s = t.spacing;
        let count = self.names.len().max(1) as f32;
        let groups = self.lanes();
        let (above, below) = self.number_widths(t);
        let pitch = width / count;
        let slot = if groups > 1. {
            (pitch - s.s2) / groups
        } else {
            pitch
        };
        if above.max(below) + s.s1 <= slot.min(if groups > 1. { s.s6 } else { slot }) {
            return (0., Vec::new(), self.name_lines(pitch - s.s1, t));
        }
        let ticks = self.ticks();
        let left = ticks
            .iter()
            .map(|(_, text)| Self::wide(text, t))
            .fold(0., f32::max)
            + s.s2;
        let names = self.name_lines((width - left) / count - s.s1, t);
        (left, ticks, names)
    }

    /// Round numbers from below the smallest to above the largest value.
    fn ticks(&self) -> Vec<(f64, String)> {
        let (low, high) = self.range();
        let rough = (high - low) / 4.;
        let unit = 10_f64.powf(rough.log10().floor());
        let steps = [1., 2., 5., 10.];
        let step = steps.iter().map(|n| n * unit).find(|n| *n >= rough * 0.999);
        let step = step.unwrap_or(unit * 10.);
        let digits = (-step.log10().floor()).clamp(0., 9.) as usize;
        let (first, last) = ((low / step).floor() as i64, (high / step).ceil() as i64);
        let tick = |i| {
            let value = i as f64 * step;
            let text = match &self.format.0 {
                Some(format) => format(value),
                None => write_number(value, digits, [',', '.']),
            };
            (value, text)
        };
        (first..=last).map(tick).collect()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, row) = (t.spacing, Self::small(t).1);
        let across = self.lies(r.width, Some(r.height), ctx);
        let over = across && self.rows(r.width, ctx).0;
        // Lying names stand clear of the edge of the light behind the marked row.
        let edge = if across {
            s.s1_5.min(r.width * 0.1)
        } else {
            0.
        };
        let legend = self.legend(r.width, t);
        let top = r.y + Self::legend_height(legend.as_ref(), t);
        let legend = legend.unwrap_or_default().into_iter();
        let legend = legend
            .map(|l| Rect::new(r.x + edge + l.x, r.y + l.y, l.width, l.height))
            .collect();
        let (above, below) = self.number_widths(t);
        let count = self.names.len().max(1) as f32;
        let groups = self.lanes();
        let high = (r.bottom() - top).max(0.);
        let room = |width: f32| if width > 0. { width + s.s1 } else { 0. };
        let mut plan = Plan {
            across,
            over,
            top,
            legend,
            range: self.range(),
            ..Plan::default()
        };
        if across {
            let (_, side, bar, pitch) = self.rows(r.width, ctx);
            let r = Rect::new(r.x + edge, r.y, r.width - 2. * edge, r.height);
            // With less height than it asked for, everything moves together.
            let tight = (high / (pitch * count - s.s2)).min(1.);
            plan.pitch = pitch * tight;
            plan.bar = bar * tight;
            plan.step = (bar + s.s0_5) * tight;
            let (left, right) = (side + room(below), room(above));
            let bars = groups * plan.step;
            let wide = (r.width - left - right).max(1.);
            plan.plot = Rect::new(r.x + left, top, wide, plan.pitch * count);
            for (i, name) in self.names.iter().enumerate() {
                let y = top + i as f32 * plan.pitch;
                let place = if over {
                    Rect::new(r.x, y, r.width, row)
                } else {
                    let middle = y + (bars - s.s0_5).max(row) * 0.5;
                    Rect::new(r.x, middle - row * 0.5, side - s.s2, row)
                };
                plan.names.push((place, vec![name.clone()]));
            }
        } else {
            let (left, ticks, lines) = self.scale(r.width, ctx);
            let direct = ticks.is_empty();
            if let (Some(first), Some(last)) = (ticks.first(), ticks.last()) {
                plan.range = (first.0, last.0);
            }
            plan.ticks = ticks;
            let left = r.x + left;
            let pitch = (r.right() - left).max(1.) / count;
            let rows = lines.iter().flatten().map(Vec::len).max().unwrap_or(1) as f32;
            let foot = r.bottom() - rows * row;
            let number = |shown: bool| if shown { row + s.s0_5 } else { 0. };
            let up = if direct {
                number(plan.range.1 > 0.)
            } else {
                row * 0.5
            };
            let down = s.s1_5 + number(direct && plan.range.0 < 0.);
            let plot = (foot - down - top - up).max(1.);
            plan.plot = Rect::new(left, top + up, (r.right() - left).max(1.), plot);
            plan.pitch = pitch;
            let gap = if groups > 1. {
                s.s0_5.min(pitch * 0.1)
            } else {
                0.
            };
            plan.bar = (((pitch * 0.72) - gap * (groups - 1.)) / groups).clamp(1., s.s6);
            plan.step = plan.bar + gap;
            match lines {
                Some(lines) => {
                    for (i, lines) in lines.into_iter().enumerate() {
                        let x = left + i as f32 * pitch;
                        let high = lines.len() as f32 * row;
                        plan.names.push((Rect::new(x, foot, pitch, high), lines));
                    }
                }
                None => {
                    // Every so many names, so that each one shown is whole.
                    let longest = self
                        .names
                        .iter()
                        .map(|n| Self::wide(n, t))
                        .fold(0., f32::max);
                    let every = ((longest + s.s2) / pitch).ceil().max(1.);
                    let mut free = r.x;
                    for (i, name) in self.names.iter().enumerate() {
                        let middle = left + (i as f32 + 0.5) * pitch;
                        let wide = Self::wide(name, t).min(r.width);
                        let x = (middle - wide * 0.5).clamp(r.x, r.right() - wide);
                        // The last one moves in from the edge and may find its place taken.
                        let shown = i % every as usize == 0 && x >= free;
                        if shown {
                            free = x + wide + s.s2;
                        }
                        let lines = shown.then(|| name.clone()).into_iter().collect();
                        plan.names.push((Rect::new(x, foot, wide, row), lines));
                    }
                }
            }
        }
        self.plan = plan;
    }

    /// How far a value is from the start of the plot, along the bars.
    fn along(&self, value: f64) -> f32 {
        let (low, high) = self.plan.range;
        let part = ((value - low) / (high - low)) as f32;
        let plot = self.plan.plot;
        if self.plan.across {
            plot.x + part * plot.width
        } else {
            plot.bottom() - part * plot.height
        }
    }

    /// The box of a bar. One with no value is a line at zero.
    fn bar(&self, (name, group): (usize, usize)) -> Rect {
        let plan = &self.plan;
        let groups = self.lanes();
        let (base, end, group) = if self.stacked {
            let i = name * self.groups.len() + group;
            let base = if group == 0 {
                0.
            } else {
                self.ends[i - 1].unwrap_or(0.)
            };
            (base, self.ends[i].unwrap_or(base), 0)
        } else {
            (0., self.value(name, group).unwrap_or(0.), group)
        };
        let zero = self.along(base);
        let end = self.along(end);
        let (from, to) = (zero.min(end), zero.max(end));
        let start = name as f32 * plan.pitch + group as f32 * plan.step;
        if plan.across {
            // Below or beside its name, which stands at the top of the same room.
            let place = plan.names[name].0;
            let bars = groups * plan.step - (plan.step - plan.bar);
            let y = if plan.over {
                place.bottom() + (plan.step - plan.bar)
            } else {
                place.center().y - bars * 0.5
            };
            Rect::new(from, y + group as f32 * plan.step, to - from, plan.bar)
        } else {
            let side = plan.pitch - groups * plan.step + (plan.step - plan.bar);
            Rect::new(plan.plot.x + start + side * 0.5, from, plan.bar, to - from)
        }
    }

    /// The whole room that belongs to a name.
    fn band(&self, name: usize) -> Rect {
        let (plan, r) = (&self.plan, self.control.bounds);
        let start = name as f32 * plan.pitch;
        if plan.across {
            Rect::new(r.x, plan.plot.y + start, r.width, plan.pitch)
        } else {
            Rect::new(
                plan.plot.x + start,
                plan.top,
                plan.pitch,
                r.bottom() - plan.top,
            )
        }
    }

    fn hit(&self, pos: Point) -> Option<(usize, usize)> {
        let plan = &self.plan;
        if self.groups.is_empty() || !self.control.bounds.contains(pos) {
            return None;
        }
        let name = (0..self.names.len()).find(|&i| self.band(i).contains_half_open(pos))?;
        if self.stacked {
            let group = (0..self.groups.len())
                .find(|&g| self.bar((name, g)).contains_half_open(pos))
                .unwrap_or(0);
            return Some((name, group));
        }
        let first = self.bar((name, 0));
        let from = if plan.across {
            pos.y - first.y
        } else {
            pos.x - first.x
        };
        let group = ((from / plan.step).max(0.) as usize).min(self.groups.len() - 1);
        Some((name, group))
    }

    /// The card with the values of a name, beside the bar it belongs to.
    fn paint_card(&self, c: &mut Canvas<'_>, at: (usize, usize), ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let (size, row) = Self::small(t);
        let many = self.groups.len() > 1;
        let lines: Vec<_> = (0..self.groups.len())
            .map(|g| (g, self.groups[g].name.as_str(), self.written((at.0, g))))
            .collect();
        let bold = |text: &str| {
            font::measure_text(text, size, FontWeight::SemiBold)
                .width
                .ceil()
                + 1.
        };
        let square = if many { s.s3 + s.s1 } else { 0. };
        let line = |(_, name, value): &(usize, &str, String)| {
            let gap = if many { s.s4 } else { 0. };
            square + Self::wide(name, t) + gap + bold(value)
        };
        let heading;
        let name = if self.stacked {
            heading = self.category(at.0);
            &heading
        } else {
            &self.names[at.0]
        };
        let inner = lines.iter().map(line).fold(Self::wide(name, t), f32::max);
        let r = self.control.bounds;
        let wide = (inner + 2. * s.s3).min(r.width);
        let high = (lines.len() + 1) as f32 * (row + s.s0_5) + 2. * s.s2 - s.s0_5;
        let bar = self.bar(at);
        let (x, y) = if self.plan.across {
            let below = self.band(at.0).bottom();
            let y = if below + high <= r.bottom() {
                below
            } else {
                self.band(at.0).y - high
            };
            (bar.center().x - wide * 0.5, y)
        } else {
            // Beside the bars, so that they stay in view.
            let band = self.band(at.0);
            let right = band.right() + s.s1;
            let x = if right + wide <= r.right() {
                right
            } else {
                band.x - s.s1 - wide
            };
            (x, bar.y.min(self.along(0.)) - s.s2)
        };
        let x = x.clamp(r.x, (r.right() - wide).max(r.x));
        let y = y.clamp(r.y.min(r.bottom() - high), r.bottom() - high);
        let card = Rect::new(x, y, wide, high);
        surface(c, card, CornerRadii::all(t.radii.md), 3, ctx);
        let mut place = Rect::new(x + s.s3, y + s.s2, wide - 2. * s.s3, row);
        line_label(c, place, name, size, FontWeight::Regular, p.muted, false);
        for (group, name, value) in &lines {
            place.y += row + s.s0_5;
            if many {
                self.paint_square(c, place, *group, t);
            }
            let number = bold(value).min(place.width);
            let words = Rect::new(
                place.x + square,
                place.y,
                place.width - square - number,
                row,
            );
            line_label(c, words, name, size, FontWeight::Regular, p.text, false);
            let end = if many {
                place.right() - number
            } else {
                place.x
            };
            let end = Rect::new(end, place.y, number, row);
            line_label(c, end, value, size, FontWeight::SemiBold, p.text, false);
        }
    }

    fn paint_square(&self, c: &mut Canvas<'_>, line: Rect, group: usize, t: &Theme) {
        let side = t.spacing.s3;
        let place = Rect::new(line.x, line.center().y - side * 0.5, side, side);
        c.fill_rounded_rect(place, CornerRadii::all(t.radii.xs), data_color(t, group));
    }

    /// Goes to the bar that is `by` names and `beside` groups further.
    fn go(&mut self, by: isize, beside: isize) {
        let last = (self.names.len() - 1, self.groups.len() - 1);
        self.hover = None;
        self.active = Some(match self.active {
            None if by < 0 => (last.0, 0),
            None => (0, 0),
            Some((name, group)) => (
                name.saturating_add_signed(by).min(last.0),
                group.saturating_add_signed(beside).min(last.1),
            ),
        });
    }
}

impl Widget for BarChart {
    fn id(&self) -> WidgetId {
        self.control.id
    }

    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let s = t.spacing;
        let wide = if c.max_width.is_finite() {
            c.max_width
        } else {
            s.s8 * 12.
        };
        let legend = Self::legend_height(self.legend(wide, t).as_ref(), t);
        let high = if self.lies(wide, None, ctx) {
            self.rows(wide, ctx).3 * self.names.len() as f32
        } else {
            s.s8 * 7.
        };
        c.constrain(Size::new(wide, legend + high))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let bars = self.names.len() * self.groups.len();
        let semantics = if bars > 1 {
            let place = |(name, group): (usize, usize)| (name * self.groups.len() + group) as f64;
            let text = self
                .active
                .map_or_else(|| self.summary(), |at| self.words(at));
            Semantics::new(AccessRole::Slider)
                .with_role_description("bar chart")
                .with_value(AccessValue::Number {
                    now: self.active.map_or(0., place),
                    min: 0.,
                    max: (bars - 1) as f64,
                    step: 1.,
                    text: Some(text),
                })
        } else {
            Semantics::new(AccessRole::Image).with_text_value(self.summary())
        };
        let name = if self.label.is_empty() {
            "Bar chart"
        } else {
            &self.label
        };
        LayoutNode::new(self.id(), "BarChart", WidgetRole::Control, r)
            .with_interactive(bars > 1)
            .with_contrast(p.muted, p.surface, false)
            .with_semantics(semantics.named(name))
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s, plan) = (&t.palette, t.spacing, &self.plan);
        let r = self.control.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let (size, row) = Self::small(t);
        let (plain, line) = (FontWeight::Regular, t.border_width());
        for (i, place) in plan.legend.iter().enumerate() {
            self.paint_square(c, *place, i, t);
            let skip = s.s3 + s.s1;
            let words = Rect::new(place.x + skip, place.y, place.width - skip, place.height);
            line_label(c, words, &self.groups[i].name, size, plain, p.text, false);
        }
        if self.names.is_empty() || self.groups.is_empty() {
            line_label(c, r, "No values", size, plain, p.muted, true);
            self.control.focus(c, ctx);
            return;
        }
        let chosen = self.active();
        if let Some(at) = chosen {
            let round = CornerRadii::all(t.radii.sm);
            c.fill_rounded_rect(self.band(at.0), round, p.hover);
        }
        for (value, text) in &plan.ticks {
            let y = self.along(*value);
            c.fill_rect(
                Rect::new(plan.plot.x, y, plan.plot.width, line),
                p.border_subtle,
            );
            let x = plan.plot.x - s.s2 - Self::wide(text, t);
            c.draw_text(text, Point::new(x, y - row * 0.5), size, plain, p.muted);
        }
        let zero = self.along(0.);
        for (n, (place, lines)) in plan.names.iter().enumerate() {
            for (g, group) in self.groups.iter().enumerate() {
                if self.stacked && self.total(n).is_none() {
                    break;
                }
                let Some(value) = group.values[n] else {
                    continue;
                };
                let bar = self.bar((n, g));
                let last = g + 1 == self.groups.len();
                // A trailing measured zero has no surface of its own to round.
                let reaches_end =
                    self.stacked && self.ends[n * self.groups.len() + g] == self.total(n);
                let corner = if self.stacked && !reaches_end {
                    0.
                } else {
                    t.radii.xs.min(plan.bar * 0.5)
                };
                let mut round = CornerRadii::all(0.);
                let far = if plan.across { value > 0. } else { value < 0. };
                // Round where it ends, straight where it starts.
                match (plan.across, far) {
                    (true, true) => (round.top_right, round.bottom_right) = (corner, corner),
                    (true, false) => (round.top_left, round.bottom_left) = (corner, corner),
                    (false, true) => (round.bottom_left, round.bottom_right) = (corner, corner),
                    (false, false) => (round.top_left, round.top_right) = (corner, corner),
                }
                c.fill_rounded_rect(bar, round, data_color(t, g));
                if chosen == Some((n, g)) && self.groups.len() > 1 {
                    let edge = t.focus_width * 0.75;
                    c.stroke_rounded_rect(bar, round, edge, p.text);
                }
                if !plan.ticks.is_empty() || (self.stacked && !last) {
                    continue;
                }
                let value = self.total(n).unwrap_or(value);
                let text = self.write(value);
                let w = Self::wide(&text, t);
                let at = match (plan.across, value < 0.) {
                    (true, false) => Point::new(bar.right() + s.s1, bar.center().y - row * 0.5),
                    (true, true) => Point::new(bar.x - s.s1 - w, bar.center().y - row * 0.5),
                    (false, false) => Point::new(bar.center().x - w * 0.5, bar.y - row - s.s0_5),
                    (false, true) => Point::new(bar.center().x - w * 0.5, bar.bottom() + s.s0_5),
                };
                c.draw_text(&text, at, size, FontWeight::Medium, p.text);
            }
            for (i, words) in lines.iter().enumerate() {
                let place = Rect::new(place.x, place.y + i as f32 * row, place.width, row);
                line_label(c, place, words, size, plain, p.muted, !plan.across);
            }
        }
        let beside = |first: usize, last: usize| {
            let from = self.bar((first, 0)).y - s.s0_5;
            let to = self.bar((last, self.groups.len() - 1)).bottom() + s.s0_5;
            Rect::new(zero, from, line, to - from)
        };
        if plan.over {
            // Beside the bars only, or it runs through the names.
            for name in 0..self.names.len() {
                c.fill_rect(beside(name, name), p.border_strong);
            }
        } else if plan.across {
            c.fill_rect(beside(0, self.names.len() - 1), p.border_strong);
        } else {
            let start = Rect::new(plan.plot.x, zero, plan.plot.width, line);
            c.fill_rect(start, p.border_strong);
        }
        self.control.focus(c, ctx);
        if let Some(at) = chosen {
            self.paint_card(c, at, ctx);
        }
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.names.is_empty() || self.groups.is_empty() {
            return EventResponse::IGNORED;
        }
        let (mut r, _) = self.control.handle(e, ctx);
        let old = (self.hover, self.active);
        match e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.stacked => {
                self.hover = self.hit(*pos);
            }
            Event::PointerMove(pos) => {
                self.hover = self.hit(*pos);
                r.cursor = self.hover.map(|_| CursorIcon::Pointer);
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(at) = self.hit(*pos).filter(|_| r.handled) {
                    self.active = Some(at);
                    self.pressed = Some(at);
                }
            }
            Event::FocusLost => (self.hover, self.active) = (None, None),
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let (one, across) = (self.groups.len() < 2, self.plan.across);
                match key {
                    // With one bar at each name both pairs of arrows go along the names.
                    Key::ArrowLeft if one || !across => self.go(-1, 0),
                    Key::ArrowRight if one || !across => self.go(1, 0),
                    Key::ArrowUp if one || across => self.go(-1, 0),
                    Key::ArrowDown if one || across => self.go(1, 0),
                    Key::ArrowLeft | Key::ArrowUp => self.go(0, -1),
                    Key::ArrowRight | Key::ArrowDown => self.go(0, 1),
                    Key::Home | Key::End => {
                        let end = if *key == Key::End {
                            self.names.len() - 1
                        } else {
                            0
                        };
                        self.hover = None;
                        self.active = Some((end, self.active.map_or(0, |at| at.1)));
                    }
                    Key::Enter | Key::Character(' ') if self.active.is_some() => {
                        self.pressed = self.active;
                    }
                    Key::Escape if self.active.is_some() => self.active = None,
                    _ => return EventResponse::IGNORED,
                }
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        r.needs_repaint |= old != (self.hover, self.active);
        r
    }

    /// A screen reader steps through every bar, one group after the other at each name.
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let (bars, groups) = (self.names.len() * self.groups.len(), self.groups.len());
        let further = matches!(action, AccessAction::Increment);
        if target != self.id() || bars == 0 || !(further || *action == AccessAction::Decrement) {
            return keyboard_action(self, target, action, ctx);
        }
        let to = match self.active {
            None => 0,
            Some((name, group)) => {
                let now = name * groups + group;
                if further {
                    (now + 1).min(bars - 1)
                } else {
                    now.saturating_sub(1)
                }
            }
        };
        self.hover = None;
        self.active = Some((to / groups, to % groups));
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
}
