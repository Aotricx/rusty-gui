//! A slider with two handles.
use crate::widgets::{Control, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, AccessValue, Canvas, Constraints, CornerRadii,
    Event, EventResponse, FontWeight, Key, LayoutNode, MouseButton, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
};

/// What a press took hold of.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    Low,
    High,
    /// The part between, with how far the pointer is from the lower end.
    Both(f32),
}

/// Chooses a span on a scale: a price from 40 to 120, the middle of a clip.
///
/// Drag a handle, or the part between them to move both. The arrow keys move the handle that
/// was used last and Tab goes from the first to the second. A histogram above the track shows
/// where the things are that will be left.
///
/// ```
/// use rusty_gui::RangeSlider;
/// let mut price = RangeSlider::new(0., 500., 40., 120.)
///     .with_step(10.)
///     .with_format(|v| format!("${v:.0}"));
/// price.set_range(120., 90.);
/// assert_eq!(price.range(), (90., 120.));
/// ```
#[derive(Debug)]
pub struct RangeSlider {
    control: Control,
    min: f32,
    max: f32,
    low: f32,
    high: f32,
    // Keep the unsnapped input while builders set the step and minimum gap.
    requested: (f32, f32),
    step: f32,
    gap: f32,
    label: String,
    format: super::Own<dyn Fn(f32) -> String>,
    markers: Vec<(f32, String)>,
    hovered_cue: Option<usize>,
    kept: bool,
    bars: Vec<f32>,
    texts: [String; 2],
    hold: Option<Hold>,
    /// Whether the keys move the upper handle.
    upper: bool,
    changed: bool,
    rail: Rect,
}
impl RangeSlider {
    /// A slider from `min` to `max` that has chosen `low` to `high`.
    #[must_use]
    pub fn new(min: f32, max: f32, low: f32, high: f32) -> Self {
        let min = if min.is_finite() { min } else { 0. };
        let max = if max.is_finite() && max > min {
            max
        } else {
            min + 1.
        };
        let mut slider = Self {
            control: Control::new(),
            min,
            max,
            low: min,
            high: max,
            requested: (low, high),
            step: 1.,
            gap: 0.,
            label: "Range".into(),
            format: super::Own(Box::new(|v| format!("{}", (v * 100.).round() / 100.))),
            markers: Vec::new(),
            hovered_cue: None,
            kept: false,
            bars: Vec::new(),
            texts: Default::default(),
            hold: None,
            upper: false,
            changed: false,
            rail: Rect::ZERO,
        };
        slider.set_range(low, high);
        slider
    }
    /// The distance between two values that can be chosen.
    #[must_use]
    pub fn with_step(mut self, step: f32) -> Self {
        if step.is_finite() && step > 0. {
            self.step = step;
            self.set_range(self.requested.0, self.requested.1);
        }
        self
    }
    /// How close the handles may come to each other.
    #[must_use]
    pub fn with_min_gap(mut self, gap: f32) -> Self {
        self.gap = if gap.is_finite() {
            gap.clamp(0., self.max - self.min)
        } else {
            0.
        };
        self.set_range(self.requested.0, self.requested.1);
        self
    }
    /// What is chosen, for a screen reader: "Price".
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Writes a value, below the track and for a screen reader.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f32) -> String + 'static) -> Self {
        self.format = super::Own(Box::new(format));
        self.write();
        self
    }
    /// Mark cue points above the rail. Tap the strip to cut at the nearest cue.
    /// Page Up and Page Down jump the active handle between cues.
    #[must_use]
    pub fn with_markers(self, markers: impl IntoIterator<Item = f32>) -> Self {
        self.with_named_markers(markers.into_iter().map(|v| (v, "")))
    }
    /// Cue points with names shown on hover or focus and spoken at the handle.
    #[must_use]
    pub fn with_named_markers(
        mut self,
        markers: impl IntoIterator<Item = (f32, impl AsRef<str>)>,
    ) -> Self {
        self.hovered_cue = None;
        self.markers = markers
            .into_iter()
            .filter(|(v, _)| v.is_finite() && (self.min..=self.max).contains(v))
            .map(|(v, name)| {
                (
                    v,
                    crate::untrusted::display_text(name.as_ref()).into_owned(),
                )
            })
            .collect();
        self.markers.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.markers.dedup_by(|a, b| a.0 == b.0);
        self
    }
    /// Show the selected duration with the same formatter used for endpoints.
    #[must_use]
    pub fn with_kept_length(mut self, show: bool) -> Self {
        self.kept = show;
        self
    }
    fn nearest(&self, x: f32) -> Option<usize> {
        let v = self.value_at(x);
        self.markers
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (a.0 - v).abs().total_cmp(&(b.0 - v).abs()))
            .map(|(i, _)| i)
    }
    fn cue(&self, value: f32) -> Option<&str> {
        self.markers
            .iter()
            .find(|(v, n)| !n.is_empty() && self.snap(*v) == value)
            .map(|(_, n)| n.as_str())
    }
    fn duration(&self) -> String {
        format!("{} kept", (self.format.0)(self.high - self.low))
    }
    // Reserve room before focus or hover so the rail stays put while trimming.
    fn split_caption(&self, width: f32, size: f32) -> bool {
        if !self.kept || self.markers.is_empty() {
            return false;
        }
        let duration = self.duration();
        self.markers.iter().any(|(v, name)| {
            let caption = format!("{duration}    ·    {}  {name}", (self.format.0)(*v));
            font::measure_text(&caption, size, FontWeight::SemiBold).width > width
        })
    }
    fn footer(&self) -> bool {
        self.kept || self.markers.iter().any(|(_, n)| !n.is_empty())
    }
    /// How much there is along the scale, as bars above the track. The highest fills the room.
    #[must_use]
    pub fn with_histogram(mut self, bars: impl IntoIterator<Item = f32>) -> Self {
        self.bars = (bars.into_iter())
            .map(|b| if b.is_finite() { b.max(0.) } else { 0. })
            .collect();
        let top = self.bars.iter().fold(0_f32, |m, b| m.max(*b));
        if top > 0. {
            self.bars.iter_mut().for_each(|b| *b /= top);
        }
        self
    }
    /// The chosen span.
    #[must_use]
    pub fn range(&self) -> (f32, f32) {
        (self.low, self.high)
    }
    /// Chooses a span, in any order, moved onto the scale and its steps.
    pub fn set_range(&mut self, low: f32, high: f32) {
        let low = if low.is_finite() { low } else { self.min };
        let high = if high.is_finite() { high } else { self.max };
        self.requested = (low, high);
        let (low, high) = (self.snap(low.min(high)), self.snap(low.max(high)));
        self.high = high.max((low + self.gap).min(self.max));
        self.low = low.min(self.high - self.gap).max(self.min);
        self.write();
    }
    /// Whether the person changed the span since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Whether a handle is being dragged. Wait for its end before asking a server.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.hold.is_some()
    }
    control_accessors!();
    fn write(&mut self) {
        self.texts = [self.low, self.high].map(|v| (self.format.0)(v));
    }
    fn snap(&self, v: f32) -> f32 {
        let grid = self.min + ((v - self.min) / self.step).round() * self.step;
        // The upper endpoint competes with the last full step.
        if v >= self.max || self.max - v < (grid - v).abs() {
            self.max
        } else {
            grid.clamp(self.min, self.max)
        }
    }
    fn part(&self, v: f32) -> f32 {
        ((v - self.min) / (self.max - self.min)).clamp(0., 1.)
    }
    fn x(&self, v: f32) -> f32 {
        self.rail.x + self.rail.width * self.part(v)
    }
    fn value_at(&self, x: f32) -> f32 {
        let k = ((x - self.rail.x) / self.rail.width.max(1.)).clamp(0., 1.);
        self.min + k * (self.max - self.min)
    }
    fn move_low(&mut self, to: f32) {
        let to = self.snap(to).min(self.high - self.gap).max(self.min);
        self.changed |= to != self.low;
        self.low = to;
        self.requested = self.range();
    }
    fn move_high(&mut self, to: f32) {
        let to = self.snap(to).max(self.low + self.gap).min(self.max);
        self.changed |= to != self.high;
        self.high = to;
        self.requested = self.range();
    }
    fn drag(&mut self, x: f32) {
        match self.hold {
            Some(Hold::Low) => self.move_low(self.value_at(x)),
            Some(Hold::High) => self.move_high(self.value_at(x)),
            Some(Hold::Both(off)) => {
                let wide = self.high - self.low;
                let low = self.min
                    + (x - off - self.rail.x) / self.rail.width.max(1.) * (self.max - self.min);
                let low = self.snap(low).min(self.max - wide).max(self.min);
                self.changed |= low != self.low;
                (self.low, self.high) = (low, (low + wide).min(self.max));
                self.requested = self.range();
            }
            None => {}
        }
        self.write();
    }
    fn knob(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s2 * if ctx.compact { 1.5 } else { 1.125 }
    }
    fn bars_h(&self, ctx: &UiContext<'_>) -> f32 {
        if !self.markers.is_empty() {
            ctx.control_height() + ctx.theme.spacing.s6
        } else if self.bars.is_empty() {
            0.
        } else {
            ctx.theme.spacing.s8 * 1.5
        }
    }
    fn words(ctx: &UiContext<'_>) -> (f32, f32) {
        let size = ctx.theme.type_scale.copy;
        (size, font::line_height(size))
    }
}
impl Widget for RangeSlider {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let high = self.bars_h(ctx) + ctx.control_height() + Self::words(ctx).1;
        let high = if self.footer() {
            let (size, row) = Self::words(ctx);
            let rows = if self.split_caption(c.max_width, size) {
                2.
            } else {
                1.
            };
            high + row * rows + ctx.theme.spacing.s2
        } else {
            high
        };
        c.constrain(Size::new(ctx.theme.spacing.s8 * 9., high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let knob = Self::knob(ctx);
        let row = ctx.control_height();
        let (x, y) = (r.x + knob, r.y + self.bars_h(ctx));
        self.rail = Rect::new(x, y, (r.width - knob * 2.).max(0.), row);
        let p = &ctx.theme.palette;
        let on = !self.control.disabled;
        let side = row.max(24.);
        // The whole is the handle the keys move; the other one is a slider inside of it.
        let says = |upper: bool| {
            let i = usize::from(upper);
            let name = ["from", "to"][i];
            let (now, min, max) = if upper {
                (self.high, self.low + self.gap, self.max)
            } else {
                (self.low, self.min, self.high - self.gap)
            };
            // An immovable handle still needs a non-empty numeric range for readers.
            let min = f64::from(min.min(now));
            let max = f64::from(max.max(now));
            let mut sem = Semantics::new(AccessRole::Slider);
            let mut description = Vec::new();
            if self.kept {
                description.push(self.duration());
            }
            if !self.markers.is_empty() {
                let cues = self
                    .markers
                    .iter()
                    .map(|(v, n)| format!("{} {n}", (self.format.0)(*v)))
                    .collect::<Vec<_>>();
                description.push(format!("Page Up or Down for cues at {}", cues.join(", ")));
            }
            if !description.is_empty() {
                sem = sem.described(description.join(". "));
            }
            sem.named(format!("{}, {name}", self.label))
                .with_value(AccessValue::Number {
                    now: f64::from(now),
                    min,
                    max: max.max(min + f64::EPSILON * min.abs().max(1.)),
                    step: f64::from(self.step),
                    text: Some(self.cue(now).map_or_else(
                        || self.texts[i].clone(),
                        |n| format!("{}, {n}", self.texts[i]),
                    )),
                })
                .disabled(!on)
                .with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::Increment,
                    AccessActionKind::Decrement,
                    AccessActionKind::SetValue,
                ])
        };
        let other = !self.upper;
        let x = self.x(if other { self.high } else { self.low });
        // Where the handles meet, each keeps its own side.
        let x = if other { x } else { x - side };
        let id = self.id().derived(1 + u32::from(other));
        let side = side.min(r.width);
        let place = Rect::new(x.clamp(r.x, (r.right() - side).max(r.x)), y, side, row);
        let nodes = vec![
            LayoutNode::new(id, "RangeSliderHandle", WidgetRole::Text, place)
                .with_semantics(says(other)),
        ];
        LayoutNode::new(self.id(), "RangeSlider", WidgetRole::Control, r)
            .with_interactive(on)
            .with_contrast(p.text, p.surface, false)
            .with_semantics(says(self.upper))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let r = self.control.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let off = self.control.disabled;
        let ink = if off { p.muted } else { p.accent };
        let (a, b) = (self.x(self.low), self.x(self.high));
        if !self.bars.is_empty() {
            let count = self.bars.len() as f32;
            let pitch = self.rail.width / count;
            let gap = if pitch > 5. { 2. } else { 0. };
            let foot = self.rail.center().y - s.s1_5;
            let room = foot - r.y;
            for (i, bar) in self.bars.iter().enumerate() {
                let x = self.rail.x + i as f32 * pitch;
                let h = (bar * room).max(if *bar > 0. { 2. } else { 0. });
                let place = Rect::new(x + gap * 0.5, foot - h, pitch - gap, h);
                let middle = x + pitch * 0.5;
                let inside = middle >= a && middle <= b;
                let fill = if inside {
                    p.surface.mix(ink, 0.45)
                } else {
                    p.border_subtle
                };
                let round = CornerRadii {
                    top_left: t.radii.xs * 0.5,
                    top_right: t.radii.xs * 0.5,
                    bottom_left: 0.,
                    bottom_right: 0.,
                };
                c.fill_rounded_rect(place, round, fill);
            }
        }
        for (cue, _) in &self.markers {
            let x = self.x(*cue);
            let top = r.y + s.s1;
            let a = crate::Point::new(x, top);
            c.draw_line(
                a,
                crate::Point::new(x, self.rail.y),
                t.input_border_width(),
                p.text,
            );
            c.fill_circle(a, s.s1, p.text);
        }
        let thick = s.s1 + s.s0_5;
        let y = self.rail.center().y - thick * 0.5;
        let round = CornerRadii::all(thick * 0.5);
        let track = Rect::new(self.rail.x, y, self.rail.width, thick);
        c.fill_rounded_rect(track, round, p.surface_sunken);
        c.stroke_rounded_rect(track, round, t.border_width(), p.border);
        c.fill_rounded_rect(Rect::new(a, y, b - a, thick), round, ink);
        let knob = Self::knob(ctx);
        let hot = |upper: bool| match self.hold {
            Some(Hold::Low) => !upper,
            Some(Hold::High) => upper,
            Some(Hold::Both(_)) => true,
            None => false,
        };
        // The one that was used last lies on top.
        for upper in [!self.upper, self.upper] {
            let x = if upper { b } else { a };
            let place = Rect::new(x - knob, self.rail.center().y - knob, knob * 2., knob * 2.);
            let round = CornerRadii::all(knob);
            if !off {
                c.draw_elevation_shadow(place, round, 1, t.mode);
            }
            c.fill_rounded_rect(place, round, if off { p.bg } else { p.surface_raised });
            let (wide, ink) = if hot(upper) {
                (t.focus_width * 1.5, ink)
            } else if self.control.hovered {
                (t.focus_width, p.text)
            } else {
                (t.border_width().max(1.), p.muted)
            };
            c.stroke_rounded_rect(place, round, wide, ink);
            if ctx.is_focus_visible(self.id()) && upper == self.upper {
                c.draw_focus_ring(place, round, t.focus_width, t.focus_offset, p.focus);
            }
        }
        // Both values below their handles, moved apart where they would touch.
        let (size, row) = Self::words(ctx);
        let weight = FontWeight::Medium;
        let wide = [0, 1].map(|i| {
            let w = font::measure_text(&self.texts[i], size, weight).width;
            w.ceil() + 1.
        });
        let left = r.x;
        let right = r.right();
        let mut xs = [a - wide[0] * 0.5, b - wide[1] * 0.5];
        let apart = s.s2;
        let over = xs[0] + wide[0] + apart - xs[1];
        if over > 0. {
            xs[0] -= over * 0.5;
            xs[1] += over * 0.5;
        }
        xs[1] = xs[1].min(right - wide[1]);
        xs[0] = xs[0].min(xs[1] - apart - wide[0]).max(left);
        xs[1] = xs[1].max(xs[0] + wide[0] + apart).min(right - wide[1]);
        let y = self.rail.bottom();
        if self.footer() {
            let hovered = self.hovered_cue.and_then(|i| self.markers.get(i));
            let mut caption = if self.kept {
                self.duration()
            } else {
                String::new()
            };
            let name = if let Some((v, name)) = hovered {
                if self.kept {
                    caption.push_str("    ·    ");
                }
                caption.push_str(&(self.format.0)(*v));
                Some(name.as_str())
            } else if ctx.is_focused(self.id()) {
                self.cue(if self.upper { self.high } else { self.low })
            } else {
                None
            };
            let mut line = Rect::new(r.x, y + row + s.s2, r.width, row);
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                let sep = match (hovered.is_some(), self.kept) {
                    (true, _) => "  ",
                    (_, true) => "    ·    ",
                    _ => "",
                };
                let combined = format!("{caption}{sep}{name}");
                if self.kept
                    && line.bottom() + row <= r.bottom()
                    && font::measure_text(&combined, size, FontWeight::SemiBold).width > r.width
                {
                    line_label(c, line, &caption, size, FontWeight::SemiBold, p.text, true);
                    line.y += row;
                    caption = name.to_owned();
                } else {
                    caption = combined;
                }
            }
            line_label(c, line, &caption, size, FontWeight::SemiBold, p.text, true);
        }
        for i in 0..2 {
            let place = Rect::new(xs[i], y, wide[i], row);
            let ink = if off { p.muted } else { p.text };
            line_label(c, place, &self.texts[i], size, weight, ink, false);
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let id = self.id();
        let upper = if target == id {
            self.upper
        } else {
            target == id.derived(2)
        };
        if !self.control.disabled && [id, id.derived(1), id.derived(2)].contains(&target) {
            self.upper = upper;
            match action {
                AccessAction::Increment => self.nudge(1.),
                AccessAction::Decrement => self.nudge(-1.),
                AccessAction::SetValueNumber(to) if to.is_finite() => {
                    if upper {
                        self.move_high(*to as f32);
                    } else {
                        self.move_low(*to as f32);
                    }
                    self.write();
                }
                _ => return crate::widget::keyboard_action(self, id, action, ctx),
            }
            return EventResponse::HANDLED_REPAINT;
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.control.disabled {
            return EventResponse::IGNORED;
        }
        let mut grip = self.rail.inflate(Self::knob(ctx));
        (grip.y, grip.height) = (self.rail.y, self.rail.height);
        let mut strip = self.control.bounds;
        strip.height = if self.markers.is_empty() {
            0.
        } else {
            self.bars_h(ctx)
        };
        let old = self.control.hovered;
        match e {
            Event::PointerMove(pos) => {
                let old_cue = self.hovered_cue;
                self.hovered_cue = if strip.contains_half_open(*pos) && self.hold.is_none() {
                    self.nearest(pos.x)
                } else {
                    None
                };
                self.control.hovered =
                    grip.contains_half_open(*pos) || strip.contains_half_open(*pos);
                if self.hold.is_some() {
                    self.drag(pos.x);
                    return EventResponse {
                        cursor: Some(CursorIcon::Grabbing),
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                EventResponse {
                    needs_repaint: old != self.control.hovered || old_cue != self.hovered_cue,
                    cursor: self.control.hovered.then_some(CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if strip.contains_half_open(*pos) {
                    if let Some(i) = self.nearest(pos.x) {
                        let cue = self.markers[i].0;
                        self.upper = if self.low == self.high {
                            cue > self.high
                        } else {
                            (cue - self.high).abs() < (cue - self.low).abs()
                        };
                        if self.upper {
                            self.move_high(cue)
                        } else {
                            self.move_low(cue)
                        }
                        self.write();
                        return EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                }
                if !grip.contains_half_open(*pos) {
                    let focused = ctx.is_focused(self.id());
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                let (a, b) = (self.x(self.low), self.x(self.high));
                let near = Self::knob(ctx) * 1.5;
                let (to_a, to_b) = ((pos.x - a).abs(), (pos.x - b).abs());
                let between = pos.x > a + near && pos.x < b - near;
                self.hold = Some(if between {
                    Hold::Both(pos.x - a)
                } else if to_a == to_b {
                    // Both in one place: the side of the press says which.
                    if pos.x < a || self.high >= self.max {
                        Hold::Low
                    } else {
                        Hold::High
                    }
                } else if to_a < to_b {
                    Hold::Low
                } else {
                    Hold::High
                });
                match self.hold {
                    Some(Hold::Low) => self.upper = false,
                    Some(Hold::High) => self.upper = true,
                    _ => {}
                }
                if !between && to_a.min(to_b) > Self::knob(ctx) {
                    self.drag(pos.x);
                }
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.hold.take().is_some() => EventResponse::HANDLED_REPAINT,
            Event::FocusLost => {
                self.hovered_cue = None;
                self.hold = None;
                self.upper = false;
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id()) => {
                self.hovered_cue = None;
                let page = ((self.max - self.min) / self.step / 10.).round().max(1.);
                match key {
                    Key::Tab if modifiers.shift == self.upper => self.upper = !self.upper,
                    Key::ArrowRight | Key::ArrowUp => self.nudge(1.),
                    Key::ArrowLeft | Key::ArrowDown => self.nudge(-1.),
                    Key::PageUp | Key::PageDown if !self.markers.is_empty() => {
                        let from = if self.upper { self.high } else { self.low };
                        let mut cues = self.markers.iter().map(|(v, _)| self.snap(*v));
                        let cue = if *key == Key::PageUp {
                            cues.find(|v| *v > from).unwrap_or(self.max)
                        } else {
                            cues.rev().find(|v| *v < from).unwrap_or(self.min)
                        };
                        if self.upper {
                            self.move_high(cue)
                        } else {
                            self.move_low(cue)
                        }
                    }
                    Key::PageUp => self.nudge(page),
                    Key::PageDown => self.nudge(-page),
                    Key::Home if self.upper => self.move_high(self.low),
                    Key::Home => self.move_low(self.min),
                    Key::End if self.upper => self.move_high(self.max),
                    Key::End => self.move_low(self.high),
                    _ => return EventResponse::IGNORED,
                }
                self.write();
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}
impl RangeSlider {
    fn nudge(&mut self, steps: f32) {
        let from = if self.upper { self.high } else { self.low };
        let to = if from == self.max && steps < 0. {
            self.min + (((self.max - self.min) / self.step).ceil() + steps) * self.step
        } else {
            from + steps * self.step
        };
        if self.upper {
            self.move_high(to);
        } else {
            self.move_low(to);
        }
        self.write();
    }
}
