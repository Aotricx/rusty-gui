//! A dial with a scale, zones and a goal.
use super::write_number;
use crate::widgets::{
    data_viz::{Fill, arc},
    line_label,
};
use crate::{
    AccessRole, AccessValue, Canvas, Color, Constraints, Event, EventResponse, FontWeight,
    LayoutNode, Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, font,
};
use std::f32::consts::TAU;

/// The dial begins at the lower left and ends at the lower right, in turns from the top.
const START: f32 = -0.36;
const SWEEP: f32 = 0.72;

/// What a zone of a [`Gauge`] means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneTone {
    /// As it should be.
    Good,
    /// Worth a look.
    Warning,
    /// Somebody has to act.
    Danger,
    /// Neither good nor bad.
    Neutral,
}
impl ZoneTone {
    fn color(self, t: &Theme) -> Color {
        let p = &t.palette;
        match self {
            Self::Good => p.success,
            Self::Warning => p.warning,
            Self::Danger => p.danger,
            Self::Neutral => p.info,
        }
    }
}

/// A part of the scale with a name, from the end of the zone before it.
#[derive(Debug, Clone, PartialEq)]
pub struct GaugeZone {
    /// Where the zone ends on the scale.
    pub to: f64,
    /// Its name, shown while the value is inside: "Normal", "High".
    pub name: String,
    /// What it means.
    pub tone: ZoneTone,
}
impl GaugeZone {
    /// A zone that ends at `to`.
    #[must_use]
    pub fn new(to: f64, name: impl Into<String>, tone: ZoneTone) -> Self {
        Self {
            to,
            name: name.into(),
            tone,
        }
    }
}

/// A dial for one value on a scale: speed, load, temperature, a score.
///
/// Zones color the value and give it a name, so that nobody has to know the colors. A goal is a
/// mark on the scale. The value glides to its new place and then costs nothing.
///
/// ```
/// use rusty_gui::{Gauge, GaugeZone, ZoneTone};
/// let mut gauge = Gauge::new(0., 100., 64.)
///     .with_label("CPU")
///     .with_unit("°C")
///     .with_zones([
///         GaugeZone::new(70., "Normal", ZoneTone::Good),
///         GaugeZone::new(85., "Warm", ZoneTone::Warning),
///         GaugeZone::new(100., "Hot", ZoneTone::Danger),
///     ]);
/// gauge.set_value(88.);
/// assert_eq!(gauge.zone().map(|z| z.name.as_str()), Some("Hot"));
/// ```
#[derive(Debug)]
pub struct Gauge {
    id: WidgetId,
    bounds: Rect,
    min: f64,
    max: f64,
    value: f64,
    fill: Fill,
    decimals: usize,
    unit: String,
    label: String,
    zones: Vec<GaugeZone>,
    goal: Option<f64>,
    readout: String,
    ends: [String; 2],
}
impl Gauge {
    /// A dial from `min` to `max` that points to `value`.
    #[must_use]
    pub fn new(min: f64, max: f64, value: f64) -> Self {
        let min = if min.is_finite() { min } else { 0. };
        let max = if max.is_finite() && max > min {
            max
        } else {
            min + 1.
        };
        let mut gauge = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            min,
            max,
            value: min,
            fill: Fill::new(0.),
            decimals: 0,
            unit: String::new(),
            label: String::new(),
            zones: Vec::new(),
            goal: None,
            readout: String::new(),
            ends: [String::new(), String::new()],
        };
        gauge.set_value(value);
        gauge.fill = Fill::new(gauge.part(gauge.value));
        gauge.write();
        gauge
    }
    /// What it measures, shown below the value.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// The unit, shown behind the value.
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    /// How many digits stand after the point, up to three.
    #[must_use]
    pub fn with_decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals.min(3);
        self.write();
        self
    }
    /// Divides the scale. Give the zones from the lowest to the highest.
    #[must_use]
    pub fn with_zones(mut self, zones: impl IntoIterator<Item = GaugeZone>) -> Self {
        self.zones = zones.into_iter().filter(|z| z.to.is_finite()).collect();
        self.zones.sort_by(|a, b| a.to.total_cmp(&b.to));
        self
    }
    /// Marks a place on the scale that is to be reached.
    #[must_use]
    pub fn with_goal(mut self, goal: f64) -> Self {
        self.goal = goal.is_finite().then(|| goal.clamp(self.min, self.max));
        self
    }
    /// The value, always on the scale.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }
    /// Moves the dial. A value beyond the scale stops at its end, one that is not finite is
    /// left out.
    pub fn set_value(&mut self, value: f64) {
        if value.is_finite() {
            self.value = value.clamp(self.min, self.max);
            self.fill.target = self.part(self.value);
            self.write();
        }
    }
    /// The zone the value is in.
    #[must_use]
    pub fn zone(&self) -> Option<&GaugeZone> {
        let next = self.zones.iter().find(|z| self.value <= z.to);
        next.or(self.zones.last())
    }
    fn part(&self, value: f64) -> f32 {
        ((value - self.min) / (self.max - self.min)).clamp(0., 1.) as f32
    }
    fn write(&mut self) {
        let text = |v| write_number(v, self.decimals, [',', '.']);
        self.readout = text(self.value);
        self.ends = [text(self.min), text(self.max)];
    }
    fn ink(&self, t: &Theme) -> Color {
        self.zone().map_or(t.palette.accent, |z| z.tone.color(t))
    }
}
/// Width of the dial.
fn side(ctx: &UiContext<'_>) -> f32 {
    ctx.theme.spacing.s8 * 6.
}
/// Height of the dial without the open part at the bottom, for a width of one.
const HIGH: f32 = 0.85;
/// Size and height of the small words, with the room above the ends of the scale.
fn small(t: &Theme) -> (f32, f32) {
    let size = t.type_scale.meta.max(12.);
    (size, font::line_height(size))
}
impl Widget for Gauge {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.fill.pending()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let d = side(ctx).min(c.max_width);
        let foot = small(ctx.theme).1;
        c.constrain(Size::new(d, (d * HIGH + foot).ceil()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let mut text = self.readout.clone();
        for part in [&self.unit, self.zone().map_or(&String::new(), |z| &z.name)] {
            if !part.is_empty() {
                text.push(' ');
                text.push_str(part);
            }
        }
        let mut semantics = Semantics::new(AccessRole::ProgressBar)
            .named(if self.label.is_empty() {
                "Gauge"
            } else {
                &self.label
            })
            .with_role_description("gauge")
            .with_value(AccessValue::Number {
                now: self.value,
                min: self.min,
                max: self.max,
                step: 0.,
                text: Some(text),
            });
        if let Some(goal) = self.goal {
            let goal = write_number(goal, self.decimals, [',', '.']);
            semantics = semantics.described(format!("Goal {goal} {}", self.unit).trim_end());
        }
        LayoutNode::new(self.id, "Gauge", WidgetRole::Surface, r)
            .with_contrast(self.ink(t), t.palette.surface, true)
            .with_semantics(semantics)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let (size, row) = small(t);
        let d = r.width.min((r.height - row).max(0.) / HIGH);
        let dial = Rect::new(r.center().x - d * 0.5, r.y, d, d);
        let center = dial.center();
        let thick = (d * 0.065).max(s.s1_5);
        c.push_clip(r);
        // Zones as a thin outer scale, with a gap between them.
        let rim = (d * 0.016).max(s.s0_5);
        let gap = 0.007;
        let mut track = dial;
        if !self.zones.is_empty() {
            let mut from = 0.;
            for zone in &self.zones {
                let to = self.part(zone.to);
                let long = (to - from) * SWEEP - gap;
                if long > 0. {
                    let start = START + from * SWEEP + gap * 0.5;
                    arc(c, dial, rim, start, long, zone.tone.color(t));
                }
                from = to.max(from);
            }
            let inset = rim + s.s1;
            track = Rect::new(
                dial.x + inset,
                dial.y + inset,
                d - inset * 2.,
                d - inset * 2.,
            );
        }
        let ink = self.ink(t);
        let now = self.fill.value(t);
        arc(c, track, thick, START, SWEEP, p.border_subtle);
        if now > 0. {
            arc(c, track, thick, START, SWEEP * now, ink);
        }
        let radius = track.width * 0.5;
        let on = |part: f32, r: f32| {
            let (sin, cos) = (TAU * (START + SWEEP * part)).sin_cos();
            Point::new(center.x + sin * r, center.y - cos * r)
        };
        let ticks = if d < s.s8 * 5. { 10 } else { 20 };
        for i in 0..=ticks {
            let main = i % 5 == 0;
            let from = radius - thick - s.s1_5;
            let long = if main { s.s1_5 } else { s.s1 * 0.75 };
            let part = i as f32 / ticks as f32;
            let ink = if main { p.muted } else { p.border_strong };
            c.draw_line(on(part, from), on(part, from - long), t.border_width(), ink);
        }
        // The value ends in a knob that can be seen on any color.
        let knob = on(now, radius - thick * 0.5);
        c.fill_circle(knob, thick * 0.5 + s.s0_5, p.surface);
        c.fill_circle(knob, thick * 0.5, ink);
        c.fill_circle(knob, thick * 0.2, p.surface);
        if let Some(goal) = self.goal {
            let part = self.part(goal);
            let (a, b) = (on(part, radius + s.s0_5), on(part, radius - thick - s.s1_5));
            c.draw_line(a, b, t.focus_width + s.s1, p.surface);
            c.draw_line(a, b, t.focus_width, p.text);
        }
        let big = (t.type_scale.display * d / (s.s8 * 6.) * 1.25).max(t.type_scale.copy_lg);
        let line = font::line_height(big);
        let weight = FontWeight::SemiBold;
        let wide = font::measure_text(&self.readout, big, weight).width;
        let small = t.type_scale.copy;
        let unit = font::measure_text(&self.unit, small, FontWeight::Medium).width;
        let between = if self.unit.is_empty() { 0. } else { s.s1 };
        let x = center.x - (wide + between + unit) * 0.5;
        let y = center.y - line * 0.62;
        c.draw_text(&self.readout, Point::new(x, y), big, weight, p.text);
        let ascent = |size: f32| font::line_height(size) * 0.5 + size * 0.36;
        c.draw_text(
            &self.unit,
            Point::new(x + wide + between, y + ascent(big) - ascent(small)),
            small,
            FontWeight::Medium,
            p.muted,
        );
        let mut y = y + line;
        if !self.label.is_empty() {
            let r = Rect::new(center.x - d * 0.28, y, d * 0.56, row);
            line_label(c, r, &self.label, size, FontWeight::Medium, p.muted, true);
            y += row;
        }
        if let Some(zone) = self.zone() {
            let r = Rect::new(center.x - d * 0.28, y, d * 0.56, row);
            let ink = if ink.contrast_ratio(p.surface) >= 4.5 {
                ink
            } else {
                p.text
            };
            line_label(c, r, &zone.name, size, FontWeight::SemiBold, ink, true);
        }
        // Both ends of the scale, below the ends of the track.
        for (part, text) in [(0., &self.ends[0]), (1., &self.ends[1])] {
            let end = on(part, radius - thick * 0.5);
            let wide = font::measure_text(text, size, FontWeight::Regular).width;
            let x = (end.x - wide * 0.5).clamp(r.x, (r.right() - wide).max(r.x));
            let y = (end.y + thick * 0.5 + s.s0_5).min(r.bottom() - row);
            c.draw_text(text, Point::new(x, y), size, FontWeight::Regular, p.muted);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.fill.tick(e, ctx)
    }
}
