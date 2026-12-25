//! The steps of a longer task, and where the person is.
use super::Glide;
use crate::widgets::{Control, icon::draw_icon, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Key, LayoutNode, MouseButton, Point, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon, text::TextLayout,
    untrusted::display_text,
};

/// A step of a [`Stepper`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Step {
    /// Its name.
    pub title: String,
    /// What it asks for or what went wrong, shown when the steps are below each other.
    pub text: String,
    /// Whether something in it is wrong.
    pub error: bool,
}
impl Step {
    /// A step called `title`.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }
    /// What it asks for.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
}

/// Shows the steps of a longer task: what is done, where the person is, and what follows.
///
/// A step that is done can be pressed to go back to it; [`Self::with_free_order`] opens the ones
/// ahead as well. Steps stand next to each other, or below each other with
/// [`Self::with_vertical`]. Where the names have no room, only the present one is written, and
/// where the circles have none, there is a bar for each step.
///
/// ```
/// use rusty_gui::{Step, Stepper};
/// let mut steps = Stepper::new([Step::new("Cart"), Step::new("Address"), Step::new("Payment")])
///     .with_current(1);
/// steps.advance();
/// assert_eq!(steps.current(), 2);
/// steps.advance();
/// assert!(steps.is_finished());
/// ```
#[derive(Debug)]
pub struct Stepper {
    control: Control,
    steps: Vec<Step>,
    current: usize,
    furthest: usize,
    cursor: usize,
    free: bool,
    vertical: bool,
    label: String,
    /// How far the line is filled, in steps.
    filled: Glide,
    hover: Option<usize>,
    pressed: Option<usize>,
    chosen: Option<usize>,
    /// The circle and the whole target of every step.
    places: Vec<(Rect, Rect)>,
    /// The names and texts beside the circles, when the steps are below each other.
    words: Vec<[TextLayout; 2]>,
    names: bool,
    /// Bars in place of circles, where the steps are too many for the width.
    bars: bool,
}
impl Stepper {
    /// Begins at the first of `steps`.
    #[must_use]
    pub fn new(steps: impl IntoIterator<Item = Step>) -> Self {
        Self {
            control: Control::new(),
            steps: steps.into_iter().collect(),
            current: 0,
            furthest: 0,
            cursor: 0,
            free: false,
            vertical: false,
            label: "Steps".into(),
            filled: Glide::default(),
            hover: None,
            pressed: None,
            chosen: None,
            places: Vec::new(),
            words: Vec::new(),
            names: true,
            bars: false,
        }
    }
    /// Begins at another step.
    #[must_use]
    pub fn with_current(mut self, current: usize) -> Self {
        self.set_current(current);
        self.filled.at = self.filled.to;
        self
    }
    /// Lets the person go to steps they have not reached.
    #[must_use]
    pub fn with_free_order(mut self, free: bool) -> Self {
        self.free = free;
        self
    }
    /// Puts the steps below each other, with their texts.
    #[must_use]
    pub fn with_vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }
    /// The name of the task, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// The step the person is at. One past the last when everything is done.
    #[must_use]
    pub fn current(&self) -> usize {
        self.current
    }
    /// Whether every step is done.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.current >= self.steps.len()
    }
    /// Goes to a step. The number of steps means that all are done.
    pub fn set_current(&mut self, current: usize) {
        self.current = current.min(self.steps.len());
        self.furthest = self.furthest.max(self.current);
        self.cursor = self.current.min(self.steps.len().saturating_sub(1));
        self.filled.to = self.current as f32;
    }
    /// Goes one step on.
    pub fn advance(&mut self) {
        self.set_current(self.current + 1);
    }
    /// Goes one step back.
    pub fn back(&mut self) {
        self.set_current(self.current.saturating_sub(1));
    }
    /// Marks a step in which something is wrong, or takes the mark away.
    pub fn set_error(&mut self, step: usize, error: bool) {
        if let Some(step) = self.steps.get_mut(step) {
            step.error = error;
        }
    }
    /// The step the person went to, once.
    pub fn take_chosen(&mut self) -> Option<usize> {
        self.chosen.take()
    }
    fn open(&self, i: usize) -> bool {
        i < self.steps.len() && i != self.current && (self.free || i <= self.furthest)
    }
    fn choose(&mut self, i: usize) {
        if self.open(i) {
            self.set_current(i);
            self.chosen = Some(i);
        }
    }
    fn circle(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 - ctx.theme.spacing.s1
    }
    fn line(ctx: &UiContext<'_>) -> f32 {
        font::line_height(ctx.theme.type_scale.copy)
    }
    /// The names and texts of steps below each other, in as many lines as they need.
    fn write(&self, width: f32, ctx: &UiContext<'_>) -> Vec<[TextLayout; 2]> {
        let t = ctx.theme;
        let room = (width - Self::circle(ctx) - t.spacing.s3).max(1.);
        let (copy, label) = (t.type_scale.copy, t.type_scale.label);
        let wrap =
            |text: &str, size, weight| TextLayout::wrapped(&display_text(text), size, weight, room);
        (self.steps.iter())
            .map(|step| {
                let mut words = [
                    wrap(&step.title, copy, FontWeight::SemiBold),
                    wrap(&step.text, label, FontWeight::Regular),
                ];
                // Both stay beside the circle.
                let wide = words[0].size.width.max(words[1].size.width);
                words.iter_mut().for_each(|w| w.align_to(wide));
                words
            })
            .collect()
    }
    /// How high the words of a step are.
    fn high([title, text]: &[TextLayout; 2]) -> f32 {
        let of = |words: &TextLayout| {
            let lines = if words.text().is_empty() {
                0
            } else {
                words.lines.len()
            };
            lines as f32 * font::line_height(words.font_size)
        };
        of(title) + of(text)
    }
    /// Whether all names fit below their circles.
    fn fits(&self, width: f32, ctx: &UiContext<'_>) -> bool {
        let t = ctx.theme;
        let room = width / self.steps.len().max(1) as f32 - t.spacing.s2;
        self.steps.iter().all(|s| {
            font::measure_text(&s.title, t.type_scale.copy, FontWeight::SemiBold).width <= room
        })
    }
    fn state(&self, i: usize) -> &'static str {
        if self.steps[i].error {
            "has a problem"
        } else if i < self.current {
            "done"
        } else if i == self.current {
            "current"
        } else {
            "to do"
        }
    }
    fn summary(&self) -> String {
        match self.steps.get(self.current) {
            Some(step) => format!(
                "Step {} of {}: {}",
                self.current + 1,
                self.steps.len(),
                step.title
            ),
            None => "All steps done".into(),
        }
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.places
            .iter()
            .position(|(_, r)| r.contains_half_open(p))
    }
}
impl Widget for Stepper {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn wants_tick(&self) -> bool {
        self.filled.moving()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let n = self.steps.len() as f32;
        let circle = Self::circle(ctx);
        if self.vertical {
            let wide = |words: &TextLayout| {
                (words.lines.iter()).fold(0_f32, |most, line| most.max(line.bounds.width))
            };
            let all = self.write(f32::MAX, ctx);
            let most = all
                .iter()
                .flatten()
                .fold(0_f32, |most, words| most.max(wide(words)));
            let most = (most.ceil() + 1. + circle + s.s3).max(s.s8 * 9.);
            let width = most.min(c.max_width).max(c.min_width);
            let high: f32 = (self.write(width, ctx).iter())
                .map(|words| Self::high(words).max(circle) + s.s4)
                .sum();
            return c.constrain(Size::new(width, (high - s.s4).max(0.)));
        }
        let title = Self::line(ctx);
        let wide = if c.max_width.is_finite() {
            c.max_width
        } else {
            n * s.s8 * 4.
        };
        c.constrain(Size::new(wide, circle + s.s1_5 + title))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let s = ctx.theme.spacing;
        let d = Self::circle(ctx);
        let n = self.steps.len();
        self.words = if self.vertical {
            self.write(r.width, ctx)
        } else {
            Vec::new()
        };
        self.names = self.vertical || self.fits(r.width, ctx);
        self.bars = !self.vertical && n as f32 * (d + s.s1) > r.width;
        self.places.clear();
        let mut y = r.y;
        for i in 0..n {
            let (circle, all) = if let Some(words) = self.words.get(i) {
                let high = Self::high(words).max(d);
                let circle = Rect::new(r.x, y, d, d);
                let all = Rect::new(r.x, y, r.width, high);
                y += high + s.s4;
                (circle, all)
            } else {
                let room = r.width / n as f32;
                let x = r.x + room * i as f32;
                let circle = Rect::new(x + (room - d) * 0.5, r.y, d, d);
                (circle, Rect::new(x, r.y, room, r.height))
            };
            self.places.push((circle, all));
        }
        let p = &ctx.theme.palette;
        let id = self.control.id;
        let nodes = (self.steps.iter().zip(&self.places).enumerate())
            .map(|(i, (step, (_, place)))| {
                let words = format!("{}, {}", step.title, self.state(i));
                let node = LayoutNode::new(id.derived(i as u32), "Step", WidgetRole::Text, *place);
                node.with_contrast(p.text, p.surface, false).with_semantics(
                    Semantics::new(AccessRole::Tab)
                        .named(words)
                        .described(&step.text)
                        .selected(i == self.current)
                        .disabled(!self.open(i) && i != self.current)
                        .invalid(step.error)
                        .with_actions(&[AccessActionKind::Press]),
                )
            })
            .collect();
        let open = (0..n).any(|i| self.open(i));
        LayoutNode::new(id, "Stepper", WidgetRole::Control, r)
            .with_interactive(open && !self.control.disabled)
            .with_semantics(
                Semantics::new(AccessRole::TabList)
                    .named(&self.label)
                    .with_text_value(self.summary()),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let off = self.control.disabled;
        let accent = if off { p.border_strong } else { p.accent };
        let (gap, thick) = (s.s1_5, t.focus_width);
        // The lines between the circles fill as the person goes on.
        let lines = self.places.windows(2).enumerate();
        for (i, pair) in lines.filter(|_| !self.bars) {
            let (a, b) = (pair[0].0, pair[1].0);
            let part = (self.filled.at - i as f32).clamp(0., 1.);
            let (line, done) = if self.vertical {
                let y = a.bottom() + gap;
                let long = (b.y - gap - y).max(0.);
                let x = a.center().x - thick * 0.5;
                let line = Rect::new(x, y, thick, long);
                (line, Rect::new(x, y, thick, long * part))
            } else {
                let x = a.right() + gap;
                let long = (b.x - gap - x).max(0.);
                let y = a.center().y - thick * 0.5;
                let line = Rect::new(x, y, long, thick);
                (line, Rect::new(x, y, long * part, thick))
            };
            let round = CornerRadii::all(thick * 0.5);
            c.fill_rounded_rect(line, round, p.border);
            if part > 0. {
                c.fill_rounded_rect(done, round, accent);
            }
        }
        for (i, (step, (circle, all))) in self.steps.iter().zip(&self.places).enumerate() {
            let round = CornerRadii::all(circle.width * 0.5);
            // A step turns when the line has reached it.
            let reached = self.filled.at + 0.02 >= i as f32;
            let done = i < self.current && self.filled.at + 0.5 >= i as f32;
            let now = i == self.current && reached;
            let hot = self.hover == Some(i) && self.open(i) && !off;
            let side = s.s4;
            let mid = circle.center();
            let icon = Rect::new(mid.x - side * 0.5, mid.y - side * 0.5, side, side);
            if self.bars {
                let high = if i == self.current { s.s2 } else { s.s1 };
                let gap = s.s0_5.min(all.width * 0.25);
                let wide = all.width - gap * 2.;
                let bar = Rect::new(all.x + gap, mid.y - high * 0.5, wide, high);
                let ink = if step.error {
                    p.danger
                } else if hot {
                    p.text
                } else if i <= self.current {
                    accent
                } else {
                    p.border_strong
                };
                let round = CornerRadii::all(high.min(wide) * 0.5);
                c.fill_rounded_rect(bar, round, ink);
                if ctx.is_focus_visible(self.id()) && i == self.cursor {
                    c.draw_focus_ring(bar, round, t.focus_width, t.focus_offset, p.focus);
                }
                continue;
            }
            let wide = t.focus_width;
            if step.error {
                c.fill_rounded_rect(*circle, round, p.surface);
                c.stroke_rounded_rect(*circle, round, wide, p.danger);
                draw_icon(c, icon, IconName::Warning, wide, p.danger);
            } else if done {
                c.fill_rounded_rect(*circle, round, accent);
                draw_icon(c, icon, IconName::Check, wide, p.accent_text);
            } else {
                let fill = if hot { p.hover } else { p.surface };
                c.fill_rounded_rect(*circle, round, fill);
                let (wide, edge) = if now {
                    (wide, accent)
                } else {
                    (t.border_width(), p.border_strong)
                };
                c.stroke_rounded_rect(*circle, round, wide, edge);
                let number = (i + 1).to_string();
                let ink = if now { p.text } else { p.muted };
                let size = t.type_scale.copy;
                line_label(c, *circle, &number, size, FontWeight::SemiBold, ink, true);
            }
            if hot && done {
                c.stroke_rounded_rect(*circle, round, wide, p.text);
            }
            if ctx.is_focus_visible(self.id()) && i == self.cursor {
                c.draw_focus_ring(*circle, round, t.focus_width, t.focus_offset, p.focus);
            }
            let title = Self::line(ctx);
            let weight = if i == self.current {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            let ink = if step.error {
                crate::widgets::fields::danger_text(t)
            } else if i <= self.current && !off {
                p.text
            } else {
                p.muted
            };
            let size = t.type_scale.copy;
            if let Some(words) = self.words.get(i) {
                let x = circle.right() + s.s3;
                let mut at = Point::new(x, all.y + (all.height - Self::high(words)) * 0.5);
                for (words, ink) in words.iter().zip([ink, p.muted]) {
                    if words.text().is_empty() {
                        continue;
                    }
                    let weight = if words.font_size == size {
                        weight
                    } else {
                        words.weight
                    };
                    for n in 0..words.lines.len() {
                        c.draw_text(words.line_text(n), at, words.font_size, weight, ink);
                        at.y += font::line_height(words.font_size);
                    }
                }
            } else if self.names {
                let y = circle.bottom() + s.s1_5;
                let row = Rect::new(all.x, y, all.width, title);
                line_label(c, row, &step.title, size, weight, ink, true);
            }
        }
        if !self.names {
            let r = self.control.bounds;
            let y = r.y + Self::circle(ctx) + s.s1_5;
            let row = Rect::new(r.x, y, r.width, Self::line(ctx));
            let (size, weight) = (t.type_scale.copy, FontWeight::SemiBold);
            line_label(c, row, &self.summary(), size, weight, p.text, true);
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(action, AccessAction::Press) && !self.control.disabled {
            let id = self.control.id;
            let n = self.steps.len();
            if let Some(i) = (0..n).find(|i| id.derived(*i as u32) == target) {
                self.choose(i);
                return EventResponse {
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.control.disabled {
            return EventResponse::IGNORED;
        }
        let going = EventResponse {
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        };
        match e {
            Event::Tick { dt_ms } => {
                let moved = self.filled.step(*dt_ms, 0.004, ctx.theme.motion.reduced);
                EventResponse {
                    needs_repaint: moved,
                    request_tick: self.filled.moving(),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(*pos);
                let open = self.hover.is_some_and(|i| self.open(i));
                EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: open.then_some(CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(*pos).filter(|i| self.open(*i));
                self.hover = self.pressed;
                if self.pressed.is_none() {
                    let focused = ctx.is_focused(self.id());
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp { pos, .. } if self.pressed.is_some() => {
                let pressed = self.pressed.take();
                if let Some(i) = pressed.filter(|_| self.hit(*pos) == pressed) {
                    self.choose(i);
                }
                going
            }
            Event::FocusLost => {
                (self.hover, self.pressed) = (None, None);
                self.cursor = self.current.min(self.steps.len().saturating_sub(1));
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let reach = |i: usize| i == self.current || self.open(i);
                let n = self.steps.len();
                let to = match key {
                    Key::ArrowRight | Key::ArrowDown => (self.cursor + 1..n).find(|i| reach(*i)),
                    Key::ArrowLeft | Key::ArrowUp => (0..self.cursor).rev().find(|i| reach(*i)),
                    Key::Home => (0..n).find(|i| reach(*i)),
                    Key::End => (0..n).rev().find(|i| reach(*i)),
                    Key::Enter | Key::Character(' ') => {
                        self.choose(self.cursor);
                        return going;
                    }
                    _ => return EventResponse::IGNORED,
                };
                self.cursor = to.unwrap_or(self.cursor);
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}
impl Stepper {
    control_accessors!();
}
