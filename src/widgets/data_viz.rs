//! Compact telemetry displays. Fractions are normalized to the unit interval.
use super::{
    Control,
    activity::{ActivityState, draw_status},
    label,
};
use crate::{
    Animated, Canvas, Color, Constraints, CornerRadii, Easing, Event, EventResponse, Insets, Key,
    LayoutNode, MouseButton, Pace, Point, Rect, Size, Theme, UiContext, Widget, WidgetId,
    WidgetRole,
};
use std::f32::consts::TAU;

fn unit(x: f32) -> f32 {
    if x.is_nan() { 0. } else { x.clamp(0., 1.) }
}

// Setters have no theme. Keep the logical value immediately available and
// resolve the transition against the current motion settings on the next event.
#[derive(Debug)]
pub(super) struct Fill {
    pub(super) target: f32,
    sample: Animated<f32>,
    /// The target that `sample` is on its way to.
    aimed: f32,
}
impl Fill {
    pub(super) fn new(target: f32) -> Self {
        Self {
            target,
            sample: Animated::new(target, Pace::Normal, Easing::EaseInOutCubic),
            aimed: target,
        }
    }
    pub(super) fn value(&self, t: &Theme) -> f32 {
        super::button::sample(&self.sample, self.target, t)
    }
    /// A setter moved the value and no frame has caught up with it.
    pub(super) fn pending(&self) -> bool {
        self.sample.value() != self.target
    }
    pub(super) fn tick(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        // A value that goes on changing, as of a download, is followed at once. A slow start
        // anew with every step would never get anywhere.
        if self.target != self.aimed {
            self.aimed = self.target;
            let easing = if self.sample.active() {
                Easing::EaseOutCubic
            } else {
                Easing::EaseInOutCubic
            };
            self.sample = Animated::new(self.sample.value(), Pace::Normal, easing);
        }
        super::button::animate(&mut self.sample, self.target, event, ctx, false)
    }
}

/// Color for a normalized load, with inclusive warning and danger thresholds.
#[must_use]
pub fn load_tone(fraction: f32, warn: f32, danger: f32, theme: &Theme) -> Color {
    let p = &theme.palette;
    let f = unit(fraction);
    if f >= unit(danger) {
        p.danger
    } else if f >= unit(warn) {
        p.warning
    } else {
        p.info
    }
}

#[derive(Debug)]
pub(super) struct Frame {
    pub(super) id: WidgetId,
    pub(super) bounds: Rect,
    /// Whether the theme of the last layout runs looping indicators on its own.
    pub(super) lively: bool,
}
impl Frame {
    pub(super) fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            lively: false,
        }
    }
}

// Passive displays share clipping, intrinsic sizing, and the indicator contrast probe.
macro_rules! display_widget {
    ($name:ident) => {
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.frame.id
            }
            fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
                c.constrain(self.size(ctx))
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                self.frame.bounds = r;
                let motion = ctx.theme.motion;
                self.frame.lively = motion.is_lively() && motion.slow_ms > 0.;
                let mut node =
                    LayoutNode::new(self.id(), stringify!($name), WidgetRole::Surface, r);
                if let Some(ink) = self.indicator(ctx.theme) {
                    node = node.with_contrast(ink, ctx.theme.palette.surface, true);
                }
                if let Some(semantics) = self.semantics() {
                    node = node.with_semantics(semantics);
                }
                node
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                let r = self.frame.bounds;
                if !r.is_empty() {
                    c.push_clip(r);
                    self.draw(c, r, ctx);
                    c.pop_clip();
                }
            }
            fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
                self.tick(event, ctx)
            }
            fn wants_tick(&self) -> bool {
                self.animating()
            }
        }
    };
}
pub(super) use display_widget;
pub(super) trait DisplayWidget {
    fn size(&self, ctx: &UiContext<'_>) -> Size;
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>);
    fn tick(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    fn animating(&self) -> bool {
        false
    }
    fn indicator(&self, _: &Theme) -> Option<Color> {
        None
    }
    /// Accessibility semantics for the display; passive displays default to none.
    fn semantics(&self) -> Option<crate::Semantics> {
        None
    }
}

pub(super) use super::card::width;
pub(super) fn split_right(r: Rect, w: f32, gap: f32) -> (Rect, Rect) {
    let w = w.min(r.width);
    (
        Rect::new(r.x, r.y, r.width - w - gap, r.height),
        Rect::new(r.right() - w, r.y, w, r.height),
    )
}
fn chart_size(t: &Theme, height: f32) -> Size {
    Size::new(t.spacing.s8 * 8., height)
}

/// One additive share of a meter. Use a theme palette color.
#[derive(Clone, Copy, Debug)]
pub struct MeterPart {
    /// Share of the entire track.
    pub fraction: f32,
    /// Fill ink.
    pub color: Color,
}
/// Linear or segmented capacity meter.
#[derive(Debug)]
pub struct Meter {
    frame: Frame,
    fraction: Fill,
    segments: usize,
    parts: Vec<MeterPart>,
    marker: Option<f32>,
    label: String,
    value: String,
}
impl Meter {
    /// Creates a continuous track.
    #[must_use]
    pub fn new(fraction: f32) -> Self {
        Self {
            frame: Frame::new(),
            fraction: Fill::new(unit(fraction)),
            segments: 1,
            parts: vec![],
            marker: None,
            label: String::new(),
            value: String::new(),
        }
    }
    /// Sets the current load.
    pub fn set_fraction(&mut self, fraction: f32) {
        self.fraction.target = unit(fraction);
    }
    /// Splits the track into equal slots. Zero keeps it continuous.
    #[must_use]
    pub fn with_segments(mut self, segments: usize) -> Self {
        self.segments = segments.max(1);
        self
    }
    /// Marks a target with a haloed tick.
    #[must_use]
    pub fn with_marker(mut self, fraction: f32) -> Self {
        self.marker = Some(unit(fraction));
        self
    }
    /// Replaces the single load with additive shares, clipped at capacity.
    #[must_use]
    pub fn with_parts(mut self, parts: Vec<MeterPart>) -> Self {
        self.parts = parts;
        self
    }
    /// Adds a leading caption.
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
    /// Adds a trailing value.
    #[must_use]
    pub fn with_value(mut self, text: impl Into<String>) -> Self {
        self.value = text.into();
        self
    }
    fn header(&self, t: &Theme) -> f32 {
        if self.label.is_empty() && self.value.is_empty() {
            0.
        } else {
            t.control_heights.xs
        }
    }
}
impl DisplayWidget for Meter {
    fn semantics(&self) -> Option<crate::Semantics> {
        let now = if self.parts.is_empty() {
            self.fraction.target
        } else {
            unit(self.parts.iter().map(|p| p.fraction).sum())
        };
        Some(
            crate::Semantics::new(crate::AccessRole::ProgressBar)
                .named(if self.label.is_empty() {
                    "Usage"
                } else {
                    &self.label
                })
                .with_role_description("meter")
                .with_value(crate::AccessValue::Number {
                    now: f64::from(now),
                    min: 0.,
                    max: 1.,
                    step: 0.,
                    text: Some(if self.value.is_empty() {
                        format!("{:.0}%", now * 100.)
                    } else {
                        self.value.clone()
                    }),
                }),
        )
    }
    fn tick(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.parts.is_empty() {
            self.fraction.tick(event, ctx)
        } else {
            EventResponse::IGNORED
        }
    }
    fn animating(&self) -> bool {
        self.parts.is_empty() && self.fraction.pending()
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        chart_size(ctx.theme, self.header(ctx.theme) + ctx.theme.spacing.s4)
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        Some(self.parts.first().map_or_else(
            || load_tone(self.fraction.value(t), 0.75, 0.9, t),
            |p| p.color,
        ))
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let header = self.header(t);
        if header > 0. {
            let size = t.type_scale.label;
            let (a, b) = split_right(
                Rect::new(r.x, r.y, r.width, header),
                width(&self.value, size),
                s.s2,
            );
            label(c, a, &self.label, size, p.muted, false);
            label(c, b, &self.value, size, p.text, false);
        }
        let h = s.s2.min((r.height - header).max(0.));
        let y = r.y + header + (r.height - header - h) * 0.5;
        let count = self.segments.min((r.width / s.s1).floor().max(1.) as usize);
        let gap = s.s0_5;
        let pitch = (r.width + gap) / count as f32;
        // Multipart meters paint unused capacity as a final share so the
        // spaces between rounded ends reveal the actual surface beneath.
        let multipart = !self.parts.is_empty();
        let tail = if multipart {
            MeterPart {
                fraction: 1.,
                color: p.border_subtle,
            }
        } else {
            let fraction = self.fraction.value(t);
            MeterPart {
                fraction,
                color: load_tone(fraction, 0.75, 0.9, t),
            }
        };
        let mut parts = self.parts.iter().chain([&tail]).peekable();
        let mut start = 0.;
        for i in 0..count {
            let slot = Rect::new(r.x + i as f32 * pitch, y, pitch - gap, h);
            let corners = CornerRadii::all(if count == 1 {
                t.radii.pill
            } else {
                t.radii.xs.min(gap)
            });
            if !multipart {
                c.fill_rounded_rect(slot, corners, p.border_subtle);
            }
            while let Some(part) = parts.peek() {
                let end = unit(start + unit(part.fraction));
                let mut x = slot.x + unit(start * count as f32 - i as f32) * slot.width;
                let mut right = slot.x + unit(end * count as f32 - i as f32) * slot.width;
                if multipart && right > x {
                    // Trim only interior edges. Keep at least half of tiny shares.
                    let inset = (s.s1 * 0.5).min((right - x) * 0.25);
                    if x > slot.x {
                        x += inset;
                    }
                    if right < slot.right() {
                        right -= inset;
                    }
                }
                if right > x {
                    c.fill_rounded_rect(Rect::new(x, y, right - x, h), corners, part.color);
                }
                if end * count as f32 > (i + 1) as f32 {
                    break;
                }
                parts.next();
                start = end;
            }
        }
        if let Some(mark) = self.marker {
            let x = r.x + t.focus_width * 0.5 + mark * (r.width - t.focus_width).max(0.);
            let tick = Rect::new(x - t.focus_width * 0.5, y - s.s1, t.focus_width, h + s.s2);
            c.fill_rounded_rect(
                tick.inflate(s.s0_5),
                CornerRadii::all(t.radii.pill),
                p.surface,
            );
            c.fill_rounded_rect(tick, CornerRadii::all(t.radii.pill), p.text);
        }
    }
}
display_widget!(Meter);

fn columns(
    c: &mut Canvas<'_>,
    r: Rect,
    t: &Theme,
    count: usize,
    mut sample: impl FnMut(usize) -> (f32, Color),
) {
    let pitch = r.width / count.max(1) as f32;
    let gap = t.spacing.s1.min(pitch * 0.25);
    for i in 0..count {
        let (v, color) = sample(i);
        let height = unit(v) * r.height;
        let bar = Rect::new(
            r.x + pitch * i as f32 + gap * 0.5,
            r.bottom() - height,
            pitch - gap,
            height,
        );
        c.fill_rounded_rect(bar, CornerRadii::all(t.radii.xs), color);
    }
}
/// Per-item vertical load bars.
#[derive(Debug)]
pub struct Bars {
    frame: Frame,
    values: Vec<f32>,
    warn: f32,
    danger: f32,
    label: String,
}
impl Bars {
    /// Uses 75% warning and 90% danger by default.
    #[must_use]
    pub fn new(values: Vec<f32>) -> Self {
        Self {
            frame: Frame::new(),
            values,
            warn: 0.75,
            danger: 0.9,
            label: String::new(),
        }
    }
    /// Sets the accessible name of the chart (`"Requests per hour"`).
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
    /// Sets inclusive warning and danger thresholds.
    #[must_use]
    pub fn with_thresholds(mut self, warn: f32, danger: f32) -> Self {
        self.warn = warn;
        self.danger = danger;
        self
    }
}
impl DisplayWidget for Bars {
    fn semantics(&self) -> Option<crate::Semantics> {
        let latest = self
            .values
            .last()
            .map_or_else(String::new, |v| format!(", latest {:.0}%", unit(*v) * 100.));
        Some(
            crate::Semantics::new(crate::AccessRole::Image)
                .named(if self.label.is_empty() {
                    "Bar chart"
                } else {
                    &self.label
                })
                .with_text_value(format!("{} bars{latest}", self.values.len())),
        )
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        chart_size(ctx.theme, ctx.theme.spacing.s8 * 2.)
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        self.values
            .first()
            .map(|v| load_tone(*v, self.warn, self.danger, t))
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        columns(c, r, ctx.theme, self.values.len(), |i| {
            let v = self.values[i];
            (v, load_tone(v, self.warn, self.danger, ctx.theme))
        });
    }
}
display_widget!(Bars);

/// Availability of one reporting period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UptimeStatus {
    /// Healthy throughout.
    Up,
    /// Partial service.
    Degraded,
    /// Unavailable.
    Down,
    /// No observations.
    None,
}
/// Historical availability, redundantly encoded by height.
#[derive(Debug)]
pub struct UptimeStrip {
    frame: Frame,
    periods: Vec<UptimeStatus>,
    label: String,
}
impl UptimeStrip {
    /// Creates a strip in chronological order.
    #[must_use]
    pub fn new(periods: Vec<UptimeStatus>) -> Self {
        Self {
            frame: Frame::new(),
            periods,
            label: String::new(),
        }
    }
    /// Sets the accessible name of the strip (`"API uptime"`).
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
}
impl DisplayWidget for UptimeStrip {
    fn semantics(&self) -> Option<crate::Semantics> {
        let count = |s| self.periods.iter().filter(|p| **p == s).count();
        Some(
            crate::Semantics::new(crate::AccessRole::Image)
                .named(if self.label.is_empty() {
                    "Uptime history"
                } else {
                    &self.label
                })
                .with_text_value(format!(
                    "{} up, {} degraded, {} down",
                    count(UptimeStatus::Up),
                    count(UptimeStatus::Degraded),
                    count(UptimeStatus::Down)
                )),
        )
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        chart_size(ctx.theme, ctx.theme.spacing.s8)
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let p = &ctx.theme.palette;
        columns(c, r, ctx.theme, self.periods.len(), |i| {
            match self.periods[i] {
                UptimeStatus::Up => (1., p.success),
                UptimeStatus::Degraded => (0.68, p.warning),
                UptimeStatus::Down => (0.36, p.danger),
                UptimeStatus::None => (0.12, p.muted),
            }
        });
    }
}
display_widget!(UptimeStrip);

/// A gap-aware trend plot. Arrow keys move between finite observations.
#[derive(Debug)]
pub struct Sparkline {
    control: Control,
    values: Vec<Option<f32>>,
    goal: Option<f32>,
    active: Option<usize>,
    label: Option<String>,
}
impl Sparkline {
    /// Sets the accessible name of the plot (`"Weekly signups"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Creates a plot. Non-finite values are treated as gaps.
    #[must_use]
    pub fn new(values: Vec<Option<f32>>) -> Self {
        let mut plot = Self {
            control: Control::new(),
            values: Vec::new(),
            goal: None,
            active: None,
            label: None,
        };
        plot.set_values(values);
        plot
    }
    /// Replaces the samples without moving focus. The cursor stays at the same
    /// index unless the new series ends sooner or has a gap there.
    pub fn set_values(&mut self, mut values: Vec<Option<f32>>) {
        for value in &mut values {
            *value = value.filter(|x| x.is_finite());
        }
        self.active = self
            .active
            .filter(|&i| values.get(i).is_some_and(Option::is_some));
        self.values = values;
    }
    /// Includes a dashed reference in the vertical scale.
    #[must_use]
    pub fn with_goal(mut self, goal: f32) -> Self {
        self.goal = goal.is_finite().then_some(goal);
        self
    }
    /// Index of the observation under the pointer or keyboard cursor.
    #[must_use]
    pub fn hovered_index(&self) -> Option<usize> {
        self.active
    }
    /// Selected observation, if any.
    #[must_use]
    pub fn scrub_value(&self) -> Option<f32> {
        self.active.and_then(|i| self.values[i])
    }
    fn plot(&self, t: &Theme) -> Rect {
        self.control.bounds.inset(Insets::all(t.spacing.s1))
    }
    fn position(&self, x: f32, t: &Theme) -> Option<usize> {
        let r = self.plot(t);
        let at = unit((x - r.x) / r.width) * self.values.len().saturating_sub(1) as f32;
        self.values
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_some())
            .map(|(i, _)| i)
            .min_by(|&a, &b| (a as f32 - at).abs().total_cmp(&(b as f32 - at).abs()))
    }
    fn scrub(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, _) = self.control.handle(e, ctx);
        let old = self.active;
        match e {
            Event::PointerMove(pos)
            | Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.active = if self.control.bounds.contains(*pos) {
                    self.position(pos.x, ctx.theme)
                } else {
                    None
                }
            }
            Event::FocusLost => self.active = None,
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let mut valid = self
                    .values
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_some())
                    .map(|(i, _)| i);
                self.active = match key {
                    Key::Home => valid.next(),
                    Key::End => valid.next_back(),
                    Key::ArrowRight => valid.find(|&i| old.is_none_or(|o| i > o)).or(old),
                    Key::ArrowLeft => valid.rfind(|&i| old.is_none_or(|o| i < o)).or(old),
                    Key::Escape => None,
                    _ => return EventResponse::IGNORED,
                };
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        response.needs_repaint |= old != self.active;
        response
    }
}
/// A reading as it is said, without digits nobody needs.
fn plain(value: f32) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}
impl Widget for Sparkline {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(chart_size(ctx.theme, ctx.theme.spacing.s8 * 2.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let finite: Vec<f32> = self.values.iter().flatten().copied().collect();
        let summary = match (finite.first(), finite.last()) {
            (Some(first), Some(last)) => {
                format!("{} points, from {first:.0} to {last:.0}", finite.len())
            }
            _ => "No data".to_owned(),
        };
        // The point the arrows are on is what the person asked for.
        let summary = match (self.active, self.scrub_value()) {
            (Some(i), Some(value)) => {
                format!("{}, point {} of {}", plain(value), i + 1, self.values.len())
            }
            _ => summary,
        };
        LayoutNode::new(self.id(), "Sparkline", WidgetRole::Control, r)
            .with_semantics(
                crate::Semantics::new(crate::AccessRole::Image)
                    .named(self.label.as_deref().unwrap_or("Trend"))
                    .with_text_value(summary),
            )
            .with_contrast(ctx.theme.palette.info, ctx.theme.palette.surface, true)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.control.focus(c, ctx);
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.plot(t);
        if r.is_empty() {
            return;
        }
        let (lo, hi) = self
            .values
            .iter()
            .flatten()
            .chain(self.goal.iter())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        let y = |v: f32| {
            if hi > lo {
                r.bottom() - r.height * ((v as f64 - lo as f64) / (hi as f64 - lo as f64)) as f32
            } else {
                r.center().y
            }
        };
        let point = |i: usize, v: f32| {
            Point::new(
                if self.values.len() < 2 {
                    r.center().x
                } else {
                    r.x + r.width * (i as f32 / (self.values.len() - 1) as f32)
                },
                y(v),
            )
        };
        c.push_clip(self.control.bounds);
        if let Some(goal) = self.goal {
            let dash = t.spacing.s1;
            let mut x = r.x;
            while x < r.right() {
                c.fill_rect(
                    Rect::new(
                        x,
                        y(goal) - t.focus_width * 0.25,
                        dash.min(r.right() - x),
                        t.focus_width * 0.5,
                    ),
                    p.muted,
                );
                x += dash * 2.;
            }
        }
        let mut last = None;
        for (i, v) in self.values.iter().enumerate() {
            if let Some(v) = v {
                let q = point(i, *v);
                if let Some(prev) = last {
                    c.draw_line(prev, q, t.focus_width, p.info);
                } else if !self.values.get(i + 1).is_some_and(Option::is_some) {
                    c.fill_circle(q, t.focus_width, p.info);
                }
                last = Some(q);
            } else {
                last = None;
            }
        }
        if let Some(i) = self.active {
            if let Some(v) = self.values[i] {
                let q = point(i, v);
                c.draw_line(
                    Point::new(q.x, r.y),
                    Point::new(q.x, r.bottom()),
                    t.focus_width * 0.5,
                    p.muted,
                );
                c.fill_circle(q, t.spacing.s1, p.surface);
                c.fill_circle(q, t.spacing.s1_5 * 0.5, p.accent_ink);
            }
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.scrub(e, ctx)
    }
}

/// Headline metric with optional comparison, caption and scrubbable history.
#[derive(Debug)]
pub struct StatTile {
    frame: Frame,
    label: String,
    value: String,
    delta: Option<f32>,
    caption: String,
    plot: Option<Sparkline>,
}
impl StatTile {
    /// Creates a labeled metric.
    #[must_use]
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            frame: Frame::new(),
            label: label.into(),
            value: value.into(),
            delta: None,
            caption: String::new(),
            plot: None,
        }
    }
    /// Displays a signed percentage change.
    #[must_use]
    pub fn with_delta(mut self, percent: f32) -> Self {
        self.delta = percent.is_finite().then_some(percent);
        self
    }
    /// Shows supporting text below the value.
    #[must_use]
    pub fn with_caption(mut self, text: impl Into<String>) -> Self {
        self.caption = text.into();
        self
    }
    /// Embeds a plot and displays its active reading in the headline.
    #[must_use]
    pub fn with_sparkline(mut self, plot: Sparkline) -> Self {
        self.plot = Some(plot);
        self
    }
    /// Selected historical reading.
    #[must_use]
    pub fn scrub_value(&self) -> Option<f32> {
        self.plot.as_ref().and_then(Sparkline::scrub_value)
    }
    fn header(&self, t: &Theme) -> f32 {
        t.control_heights.xs
            + t.spacing.s8
            + if self.caption.is_empty() {
                0.
            } else {
                t.control_heights.xs
            }
    }
}
impl Widget for StatTile {
    fn id(&self) -> WidgetId {
        self.frame.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let plot = if self.plot.is_some() {
            t.spacing.s8 * 2.
        } else {
            0.
        };
        c.constrain(chart_size(t, self.header(t) + t.spacing.s3 * 2. + plot))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.frame.bounds = r;
        let t = ctx.theme;
        let pad = Insets::all(t.spacing.s3);
        let inner = r.inset(pad);
        let mut semantics = crate::Semantics::new(if self.plot.is_some() {
            crate::AccessRole::Image
        } else {
            crate::AccessRole::Group
        })
        .named(self.label.clone())
        .with_text_value(self.value.clone());
        if !self.caption.is_empty() {
            semantics = semantics.described(self.caption.clone());
        }
        let mut node = LayoutNode::new(self.id(), "StatTile", WidgetRole::Surface, r)
            .with_semantics(semantics)
            .with_contrast(t.palette.text, t.palette.surface, false)
            .with_padding(pad)
            .with_content_bounds(inner)
            .with_interactive(self.plot.is_some());
        let header = self.header(t);
        if let Some(plot) = &mut self.plot {
            let height = (inner.height - header)
                .max(ctx.control_height())
                .min(inner.height);
            node.children.push(plot.layout(
                Rect::new(inner.x, inner.bottom() - height, inner.width, height),
                ctx,
            ));
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = t.palette;
        let r = self.frame.bounds;
        let corners = CornerRadii::all(t.radii.lg);
        c.fill_rounded_rect(r, corners, p.surface);
        c.stroke_rounded_rect(r, corners, t.border_width(), p.border);
        let inner = r.inset(Insets::all(t.spacing.s3));
        let h = t.control_heights.xs;
        let size = t.type_scale.label;
        let bottom = self
            .plot
            .as_ref()
            .map_or(inner.bottom(), |plot| plot.control.bounds.y);
        c.push_clip(Rect::new(inner.x, inner.y, inner.width, bottom - inner.y));
        let mut title = Rect::new(inner.x, inner.y, inner.width, h);
        if let Some(d) = self.delta {
            let text = if d == 0. {
                "Flat".to_string()
            } else {
                format!("{d:+.1}%")
            };
            let (left, chip) = split_right(title, width(&text, size) + t.spacing.s4, t.spacing.s2);
            title = left;
            c.fill_rounded_rect(chip, CornerRadii::all(t.radii.pill), p.surface_sunken);
            label(c, chip, &text, size, p.text, true);
        }
        label(c, title, &self.label, size, p.muted, false);
        let headline = Rect::new(inner.x, title.bottom(), inner.width, t.spacing.s8);
        let readout = self.scrub_value().map(|v| v.to_string());
        label(
            c,
            headline,
            readout.as_deref().unwrap_or(&self.value),
            t.type_scale.heading,
            p.text,
            false,
        );
        label(
            c,
            Rect::new(inner.x, headline.bottom(), inner.width, h),
            &self.caption,
            size,
            p.muted,
            false,
        );
        c.pop_clip();
        if let Some(plot) = &self.plot {
            plot.paint(
                c,
                &UiContext {
                    focused: ctx.is_focused(self.id()).then_some(plot.id()),
                    ..*ctx
                },
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focused = ctx.is_focused(self.id());
        if let Some(plot) = &mut self.plot {
            plot.scrub(
                e,
                &UiContext {
                    focused: focused.then_some(plot.id()),
                    ..*ctx
                },
            )
        } else {
            EventResponse::IGNORED
        }
    }
}

// Fractions are turns clockwise from twelve o'clock. Short, round-capped
// chords keep the maximum radial error below a physical pixel at HiDPI.
pub(super) fn arc(
    c: &mut Canvas<'_>,
    r: Rect,
    thickness: f32,
    start: f32,
    fraction: f32,
    color: Color,
) {
    let f = unit(fraction);
    if f == 0. || r.is_empty() {
        return;
    }
    let center = r.center();
    let radius = (r.width.min(r.height) - thickness) * 0.5;
    if radius <= 0. {
        return;
    }
    let steps = (TAU * f * radius.sqrt() * 2.).ceil().max(1.) as usize;
    let point = |turn: f32| {
        let (sin, cos) = (TAU * turn).sin_cos();
        Point::new(center.x + sin * radius, center.y - cos * radius)
    };
    let mut prev = point(start);
    for i in 1..=steps {
        let next = point(start + f * i as f32 / steps as f32);
        c.draw_line(prev, next, thickness, color);
        prev = next;
    }
}
pub(super) fn ring(c: &mut Canvas<'_>, r: Rect, thickness: f32, f: f32, color: Color, t: &Theme) {
    arc(c, r, thickness, 0., 1., t.palette.border_subtle);
    arc(c, r, thickness, 0., f, color);
}
#[derive(Debug)]
struct Quota {
    fill: Fill,
    readout: String,
    custom: bool,
}
impl Quota {
    fn new(fraction: f32) -> Self {
        let fraction = unit(fraction);
        Self {
            fill: Fill::new(fraction),
            readout: format!("{:.0}%", fraction * 100.),
            custom: false,
        }
    }
    fn set(&mut self, fraction: f32) {
        let fraction = unit(fraction);
        if self.fill.target != fraction && !self.custom {
            self.readout = format!("{:.0}%", fraction * 100.);
        }
        self.fill.target = fraction;
    }
    fn set_readout(&mut self, text: String) {
        self.readout = text;
        self.custom = true;
    }
}

fn quota_semantics(label: &str, quota: &Quota, inner: Option<f32>) -> crate::Semantics {
    let semantics = crate::Semantics::new(crate::AccessRole::ProgressBar)
        .named(if label.is_empty() { "Gauge" } else { label })
        .with_role_description("gauge")
        .with_value(crate::AccessValue::Number {
            now: f64::from(quota.fill.target),
            min: 0.,
            max: 1.,
            step: 0.,
            text: Some(quota.readout.clone()),
        });
    match inner {
        Some(inner) => semantics.described(format!("Inner ring {:.0}%", unit(inner) * 100.)),
        None => semantics,
    }
}

/// Single quota ring with centered value.
#[derive(Debug)]
pub struct RingGauge {
    frame: Frame,
    quota: Quota,
    label: String,
}
impl RingGauge {
    /// Creates a ring labeled with its rounded percentage.
    #[must_use]
    pub fn new(fraction: f32) -> Self {
        Self {
            frame: Frame::new(),
            quota: Quota::new(fraction),
            label: String::new(),
        }
    }
    /// Sets the accessible name of the gauge (`"Disk usage"`).
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
    /// Updates the quota and default percentage, preserving a custom readout.
    pub fn set_fraction(&mut self, fraction: f32) {
        self.quota.set(fraction);
    }
    /// Overrides the percentage.
    #[must_use]
    pub fn with_readout(mut self, text: impl Into<String>) -> Self {
        self.quota.set_readout(text.into());
        self
    }
}
impl DisplayWidget for RingGauge {
    fn semantics(&self) -> Option<crate::Semantics> {
        Some(quota_semantics(&self.label, &self.quota, None))
    }
    fn tick(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.quota.fill.tick(event, ctx)
    }
    fn animating(&self) -> bool {
        self.quota.fill.pending()
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        let d = ctx.theme.spacing.s8 * 3.;
        Size::new(d, d)
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        Some(load_tone(self.quota.fill.value(t), 0.75, 0.9, t))
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let fraction = self.quota.fill.value(t);
        ring(
            c,
            r,
            t.spacing.s2,
            fraction,
            load_tone(fraction, 0.75, 0.9, t),
            t,
        );
        center_value(c, r, t.spacing.s3, &self.quota.readout, t);
    }
}
display_widget!(RingGauge);

fn center_value(c: &mut Canvas<'_>, r: Rect, pad: f32, text: &str, t: &Theme) {
    let d = r.width.min(r.height);
    let center = r.center();
    let bounds = Rect::new(center.x - d * 0.5, center.y - d * 0.5, d, d).inset(Insets::all(pad));
    let size = if width(text, t.type_scale.heading) <= bounds.width {
        t.type_scale.heading
    } else {
        t.type_scale.label
    };
    label(c, bounds, text, size, t.palette.text, true);
}
/// Two independently scaled concentric rings.
#[derive(Debug)]
pub struct DualRing {
    frame: Frame,
    outer: Quota,
    inner: Fill,
    label: String,
}
impl DualRing {
    /// Creates outer and inner quotas with the outer percentage centered.
    #[must_use]
    pub fn new(outer: f32, inner: f32) -> Self {
        Self {
            frame: Frame::new(),
            outer: Quota::new(outer),
            inner: Fill::new(unit(inner)),
            label: String::new(),
        }
    }
    /// Sets the accessible name of the gauge (`"CPU and memory"`).
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
    /// Updates both quotas and the default outer percentage, preserving a custom readout.
    pub fn set_values(&mut self, outer: f32, inner: f32) {
        self.outer.set(outer);
        self.inner.target = unit(inner);
    }
    /// Replaces the center label.
    #[must_use]
    pub fn with_readout(mut self, text: impl Into<String>) -> Self {
        self.outer.set_readout(text.into());
        self
    }
}
impl DisplayWidget for DualRing {
    fn semantics(&self) -> Option<crate::Semantics> {
        Some(quota_semantics(
            &self.label,
            &self.outer,
            Some(self.inner.target),
        ))
    }
    fn tick(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.outer
            .fill
            .tick(event, ctx)
            .merge(self.inner.tick(event, ctx))
    }
    fn animating(&self) -> bool {
        self.outer.fill.pending() || self.inner.pending()
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        let d = ctx.theme.spacing.s8 * 3. + ctx.theme.spacing.s4;
        Size::new(d, d)
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        Some(t.palette.info)
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        ring(c, r, s.s2, self.outer.fill.value(t), t.palette.info, t);
        ring(
            c,
            r.inset(Insets::all(s.s3)),
            s.s2,
            self.inner.value(t),
            t.palette.success,
            t,
        );
        center_value(c, r, s.s6, &self.outer.readout, t);
    }
}
display_widget!(DualRing);

/// A single focusable grid. Coordinates are zero-based (row, column).
#[derive(Debug)]
pub struct Heatmap {
    control: Control,
    rows: Vec<Vec<Option<f32>>>,
    cols: usize,
    active: Option<(usize, usize)>,
    offset: (usize, usize),
    /// Wheel travel that has not yet covered a whole cell.
    pending: Point,
    label: Option<String>,
}
impl Heatmap {
    /// Sets the accessible name of the grid (`"Observation density"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Creates a grid, treating missing cells in ragged rows as unobserved.
    #[must_use]
    pub fn new(rows: Vec<Vec<Option<f32>>>) -> Self {
        let cols = rows.iter().map(Vec::len).max().unwrap_or_default();
        Self {
            control: Control::new(),
            rows,
            cols,
            active: None,
            offset: (0, 0),
            pending: Point::ZERO,
            label: None,
        }
    }
    /// Returns one of four intensity levels (1 through 4), or no reading.
    #[must_use]
    pub fn level(&self, row: usize, col: usize) -> Option<u8> {
        self.rows
            .get(row)?
            .get(col)?
            .filter(|v| v.is_finite())
            .map(|v| 1 + ((unit(v) * 4.) as u8).min(3))
    }
    /// The hovered or keyboard-selected cell, including empty observations.
    #[must_use]
    pub fn active_cell(&self) -> Option<(usize, usize)> {
        self.active
    }
    fn grid(&self, t: &Theme) -> (Rect, f32, f32) {
        let d = t.spacing.s3;
        let gap = t.spacing.s1_5 * 0.5;
        let pitch = d + gap;
        let r = self.control.bounds;
        // Only whole cells: what does not fit is scrolled to.
        let whole = |cells: usize, room: f32| {
            let fit = ((room + gap) / pitch).floor().max(1.);
            ((cells as f32).min(fit) * pitch - gap).max(0.).min(room)
        };
        let w = whole(self.cols, r.width);
        let h = whole(self.rows.len(), r.height);
        (
            Rect::new(r.center().x - w * 0.5, r.center().y - h * 0.5, w, h),
            pitch,
            d,
        )
    }
    fn visible(&self, t: &Theme) -> (usize, usize) {
        let (r, pitch, d) = self.grid(t);
        let count = |len: f32| 1 + ((len - d) / pitch + 0.01).floor() as usize;
        (count(r.height), count(r.width))
    }
    fn scroll(&mut self, dx: f32, dy: f32, t: &Theme) -> bool {
        use crate::layout_engine::{ScrollAxes, ScrollState};

        let (_, pitch, _) = self.grid(t);
        let (rows, cols) = self.visible(t);
        let size = |rows: usize, cols: usize| Size::new(cols as f32 * pitch, rows as f32 * pitch);
        let mut scroll = ScrollState::new(size(self.rows.len(), self.cols), size(rows, cols));
        let origin = size(self.offset.0, self.offset.1);
        scroll.set_offset(
            origin.width + self.pending.x,
            origin.height + self.pending.y,
        );
        let wheel = scroll.apply_wheel(dx, dy, ScrollAxes::BOTH);
        super::scrollable::report_wheel(wheel);
        let x = scroll.offset_x - origin.width;
        let y = scroll.offset_y - origin.height;
        self.pending = Point::new(x % pitch, y % pitch);
        self.offset.0 = self.offset.0.saturating_add_signed((y / pitch) as isize);
        self.offset.1 = self.offset.1.saturating_add_signed((x / pitch) as isize);
        wheel.consumed_any()
    }
    fn reveal(&mut self, t: &Theme) {
        let (rows, cols) = self.visible(t);
        let adjust = |offset: usize, at: Option<usize>, visible: usize, total: usize| {
            let start = offset.min(total.saturating_sub(visible));
            at.map_or(start, |i| start.min(i).max(i.saturating_sub(visible - 1)))
        };
        self.offset = (
            adjust(
                self.offset.0,
                self.active.map(|p| p.0),
                rows,
                self.rows.len(),
            ),
            adjust(self.offset.1, self.active.map(|p| p.1), cols, self.cols),
        );
    }
    fn hit(&self, pos: Point, t: &Theme) -> Option<(usize, usize)> {
        let (r, pitch, d) = self.grid(t);
        let gap = (pitch - d) * 0.5;
        if !r.contains(pos) {
            return None;
        }
        let row = self.offset.0 + ((pos.y - r.y + gap) / pitch) as usize;
        let col = self.offset.1 + ((pos.x - r.x + gap) / pitch) as usize;
        (row < self.rows.len() && col < self.cols).then_some((row, col))
    }
}
impl Widget for Heatmap {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (_, pitch, d) = self.grid(ctx.theme);
        let len = |n: usize| (n as f32 * pitch - (pitch - d)).max(ctx.control_height());
        c.constrain(Size::new(len(self.cols), len(self.rows.len())))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        self.reveal(ctx.theme);
        let said = match self.active {
            Some((row, col)) => {
                let value = self.rows.get(row).and_then(|r| *r.get(col)?);
                let value = value
                    .filter(|v| v.is_finite())
                    .map_or_else(|| "No data".to_owned(), plain);
                format!("{value}, row {}, column {}", row + 1, col + 1)
            }
            None => format!("{} rows by {} columns", self.rows.len(), self.cols),
        };
        LayoutNode::new(self.id(), "Heatmap", WidgetRole::Control, r)
            .with_semantics(
                crate::Semantics::new(crate::AccessRole::Image)
                    .named(self.label.as_deref().unwrap_or("Density grid"))
                    .with_text_value(said),
            )
            .with_contrast(ctx.theme.palette.info, ctx.theme.palette.surface, true)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = t.palette;
        self.control.focus(c, ctx);
        let (r, pitch, d) = self.grid(t);
        c.push_clip(r);
        let radius = CornerRadii::all(t.radii.sm * 0.5);
        for y in 0..(r.height / pitch).ceil() as usize {
            for x in 0..(r.width / pitch).ceil() as usize {
                let cell = Rect::new(r.x + x as f32 * pitch, r.y + y as f32 * pitch, d, d);
                let pos = (self.offset.0 + y, self.offset.1 + x);
                c.fill_rounded_rect(cell, radius, p.border_subtle);
                if let Some(level) = self.level(pos.0, pos.1) {
                    let inset = (4 - level) as f32 * t.focus_width * 0.5;
                    let ink = p.info.mix(p.text, (level - 1) as f32 / 4.);
                    c.fill_rounded_rect(cell.inset(Insets::all(inset)), radius.inner(inset), ink);
                }
                if self.active == Some(pos) {
                    c.stroke_rounded_rect(cell, radius, t.focus_width * 2., p.surface);
                    c.stroke_rounded_rect(cell, radius, t.focus_width, p.focus);
                }
            }
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.cols == 0 {
            return EventResponse::IGNORED;
        }
        let (mut resp, _) = self.control.handle(e, ctx);
        let old = self.active;
        let (mut row, mut col) = old.unwrap_or_default();
        match e {
            Event::PointerMove(pos)
            | Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.active = self.hit(*pos, ctx.theme);
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.control.bounds.contains(*pos) => {
                let previous = self.offset;
                if !self.scroll(*delta_x, *delta_y, ctx.theme) {
                    return EventResponse::IGNORED;
                }
                if self.offset == previous {
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                self.active = self.hit(*pos, ctx.theme);
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                self.active = None;
                self.pending = Point::ZERO;
            }
            Event::ScrollPhase {
                phase: crate::ScrollPhase::Began,
                ..
            } => self.pending = Point::ZERO,
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                match key {
                    Key::ArrowLeft => col = col.saturating_sub(1),
                    Key::ArrowRight => col = (col + 1).min(self.cols - 1),
                    Key::ArrowUp => row = row.saturating_sub(1),
                    Key::ArrowDown => row = (row + 1).min(self.rows.len() - 1),
                    Key::Home => {
                        row = 0;
                        col = 0;
                    }
                    Key::End => {
                        row = self.rows.len() - 1;
                        col = self.cols - 1;
                    }
                    _ => return EventResponse::IGNORED,
                }
                self.active = Some((row, col));
                self.pending = Point::ZERO;
                self.reveal(ctx.theme);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        resp.needs_repaint |= old != self.active;
        resp
    }
}

/// A labeled entry on a timeline.
#[derive(Debug, Clone)]
pub struct TimelineEvent {
    /// Text shown beside the marker.
    pub label: String,
    /// Shape and tone of its marker.
    pub state: ActivityState,
}
impl TimelineEvent {
    /// Creates a timeline entry.
    #[must_use]
    pub fn new(label: impl Into<String>, state: ActivityState) -> Self {
        Self {
            label: label.into(),
            state,
        }
    }
}
/// Ordered activity history with an optional present-time divider.
#[derive(Debug)]
pub struct Timeline {
    frame: Frame,
    entries: Vec<TimelineEvent>,
    now: Option<usize>,
    label: String,
}
impl Timeline {
    /// Preserves input order.
    #[must_use]
    pub fn new(entries: Vec<TimelineEvent>) -> Self {
        Self {
            frame: Frame::new(),
            entries,
            now: None,
            label: String::new(),
        }
    }
    /// Sets the accessible name of the timeline (`"Release history"`).
    #[must_use]
    pub fn with_label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }
    /// Inserts a labeled divider before the given entry, or at the end.
    #[must_use]
    pub fn with_now(mut self, index: usize) -> Self {
        self.now = Some(index.min(self.entries.len()));
        self
    }
}
impl DisplayWidget for Timeline {
    fn semantics(&self) -> Option<crate::Semantics> {
        let events: Vec<String> = self
            .entries
            .iter()
            .map(|e| format!("{}: {}", e.label, e.state.label()))
            .collect();
        Some(
            crate::Semantics::new(crate::AccessRole::List)
                .named(if self.label.is_empty() {
                    "Event history"
                } else {
                    &self.label
                })
                .with_text_value(events.join("; "))
                .with_actions(&[]),
        )
    }
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        chart_size(
            ctx.theme,
            ctx.theme.control_heights.md
                * (self.entries.len() + usize::from(self.now.is_some())) as f32,
        )
    }
    fn indicator(&self, t: &Theme) -> Option<Color> {
        Some(t.palette.text)
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = t.palette;
        let h = t.control_heights.md;
        let x = r.x + t.spacing.s2;
        let mut y = r.y + h * 0.5;
        let end = r.y + self.size(ctx).height - h * 0.5;
        if end > y {
            c.draw_line(
                Point::new(x, y),
                Point::new(x, end),
                t.focus_width * 0.5,
                p.border_strong,
            );
        }
        for i in 0..=self.entries.len() {
            if self.now == Some(i) {
                let w = width("Now", t.type_scale.label);
                let (line, text) = split_right(
                    Rect::new(x, y - h * 0.5, r.width - t.spacing.s2, h),
                    w,
                    t.spacing.s2,
                );
                c.draw_line(
                    Point::new(x, y),
                    Point::new(line.right(), y),
                    t.focus_width,
                    p.accent_ink,
                );
                label(c, text, "Now", t.type_scale.label, p.accent_ink, false);
                y += h;
            }
            if let Some(entry) = self.entries.get(i) {
                c.fill_circle(Point::new(x, y), t.spacing.s2, p.surface);
                draw_status(c, Point::new(x, y), entry.state, false, t);
                label(
                    c,
                    Rect::new(r.x + t.spacing.s6, y - h * 0.5, r.width - t.spacing.s6, h),
                    &entry.label,
                    t.type_scale.copy,
                    p.text,
                    false,
                );
                y += h;
            }
            if y > r.bottom() + h * 0.5 {
                break;
            }
        }
    }
}
display_widget!(Timeline);

pub(super) fn advance(phase: &mut f32, event: &Event, t: &Theme) -> EventResponse {
    let period = t.motion.slow_ms * 6.;
    if t.motion.reduced || !period.is_finite() || period <= 0. || matches!(event, Event::FocusLost)
    {
        return EventResponse::IGNORED;
    }
    let mut response = EventResponse {
        // Calm themes remain manually driven. A lively loading indicator
        // requests frames on entry and keeps its clock across input events.
        request_tick: t.motion.is_lively(),
        ..EventResponse::IGNORED
    };
    if let Event::Tick { dt_ms } = event {
        if dt_ms.is_finite() && *dt_ms > 0. {
            *phase = (*phase + dt_ms / period).fract();
            response.needs_repaint = true;
        }
    }
    response
}
/// A loading placeholder with a gently traveling highlight.
#[derive(Debug)]
pub struct Skeleton {
    frame: Frame,
    phase: f32,
}
impl Default for Skeleton {
    fn default() -> Self {
        Self::new()
    }
}
impl Skeleton {
    /// Creates a rounded block.
    #[must_use]
    pub fn new() -> Self {
        Self {
            frame: Frame::new(),
            phase: 0.,
        }
    }
}
impl DisplayWidget for Skeleton {
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        chart_size(ctx.theme, ctx.control_height())
    }
    fn tick(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        advance(&mut self.phase, e, ctx.theme)
    }
    fn animating(&self) -> bool {
        self.frame.lively
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let corners = CornerRadii::all(t.radii.sm);
        let base = t.palette.border_subtle;
        c.fill_rounded_rect(r, corners, base);
        if t.motion.reduced || r.is_empty() {
            return;
        }
        // Sweep a smooth band through the same rounded silhouette.
        let span = r.width * 0.4;
        let center = r.x - span + self.phase * (r.width + 2. * span);
        let step = t.spacing.s0_5;
        for i in 0..(r.width / step).ceil() as usize {
            let x = r.x + i as f32 * step;
            let distance = (x + step * 0.5 - center).abs() / span;
            if distance < 1. {
                let strength = 0.25 * (1. + (distance * TAU * 0.5).cos());
                c.push_clip(Rect::new(x, r.y, step, r.height));
                c.fill_rounded_rect(r, corners, base.mix(t.palette.border_strong, strength));
                c.pop_clip();
            }
        }
    }
}
display_widget!(Skeleton);

/// Placeholder text rows with a shorter final line.
#[derive(Debug)]
pub struct SkeletonText {
    frame: Frame,
    block: Skeleton,
    lines: usize,
}
impl SkeletonText {
    /// Reserves the given number of lines.
    #[must_use]
    pub fn new(lines: usize) -> Self {
        Self {
            frame: Frame::new(),
            block: Skeleton::new(),
            lines,
        }
    }
}
impl DisplayWidget for SkeletonText {
    fn size(&self, ctx: &UiContext<'_>) -> Size {
        chart_size(ctx.theme, ctx.theme.spacing.s5 * self.lines as f32)
    }
    fn tick(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.lines == 0 {
            return EventResponse::IGNORED;
        }
        self.block.tick(e, ctx)
    }
    fn animating(&self) -> bool {
        self.frame.lively && self.lines > 0
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let s = ctx.theme.spacing;
        for i in 0..self.lines {
            let y = r.y + i as f32 * s.s5;
            if y >= r.bottom() {
                break;
            }
            let w = if i + 1 == self.lines {
                r.width * 0.64
            } else {
                r.width
            };
            self.block.draw(c, Rect::new(r.x, y, w, s.s3), ctx);
        }
    }
}
display_widget!(SkeletonText);
