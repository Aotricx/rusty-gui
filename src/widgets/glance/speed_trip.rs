//! How fast it goes, and the trip so far.
use super::{line::*, *};
use crate::AccessAction;

const DIAL: usize = 0;
const TRACE: usize = 1;
const TITLE: usize = 2;
const DETAIL: usize = 3;
const RESET: &str = "reset";
/// The dial is open at the bottom, a quarter of the way.
const OPEN: f32 = std::f32::consts::FRAC_PI_4;
const START: f32 = -std::f32::consts::PI + OPEN;
const SWEEP: f32 = std::f32::consts::TAU - 2. * OPEN;

/// A speed on a dial with the limit of the road, the last minutes as a line, and the trip.
///
/// The hand glides from one reading to the next. The large size has a button for a new trip.
pub struct SpeedTrip {
    card: GlanceCard,
    strip: ActionStrip,
    title: String,
    speed: Glide,
    top: f32,
    unit: String,
    limit: Option<(f32, String)>,
    trace: Vec<f32>,
    trip: (String, String),
    format: Box<dyn Fn(f32) -> String>,
    pace: f32,
    reset_name: String,
    reset: bool,
    button: Rect,
}
impl SpeedTrip {
    /// A dial from zero to `top`, in the unit of the readings.
    pub fn new(top: f32) -> Self {
        Self {
            card: GlanceCard::new(),
            strip: ActionStrip::new(),
            title: "Speed".into(),
            speed: Glide::default(),
            top: if top.is_finite() { top.max(1.) } else { 100. },
            unit: "km/h".into(),
            limit: None,
            trace: Vec::new(),
            trip: Default::default(),
            format: Box::new(|v| format!("{v:.0}")),
            pace: 1000.,
            reset_name: "New trip".into(),
            reset: false,
            button: Rect::ZERO,
        }
    }
    glance_accessors!();
    /// The name of the card for screen readers.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// The unit under the number. The default is "km/h".
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    /// How a speed is written. The default has no decimals.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Box::new(format);
        self
    }
    /// The speed at the start.
    #[must_use]
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.speed = Glide::at(self.inside(speed));
        self
    }
    /// A new reading. The dial glides to it.
    pub fn set_speed(&mut self, speed: f32) {
        let to = self.inside(speed);
        if to != self.speed.target() {
            self.speed.go(to, self.pace);
        }
    }
    /// The speed that was last set.
    #[must_use]
    pub fn speed(&self) -> f32 {
        self.speed.target()
    }
    /// How long it is from one reading to the next, in milliseconds. The default is a second.
    #[must_use]
    pub fn with_reading_interval(mut self, ms: f32) -> Self {
        self.pace = ms.max(0.);
        self
    }
    /// The limit here and the words for it, such as "Limit 50".
    #[must_use]
    pub fn with_limit(mut self, limit: f32, words: impl Into<String>) -> Self {
        self.set_limit(Some((limit, words.into())));
        self
    }
    /// Changes the limit, or takes it away where none is known.
    pub fn set_limit(&mut self, limit: Option<(f32, String)>) {
        self.limit = limit.filter(|l| l.0.is_finite() && l.0 > 0.);
    }
    /// Whether the last reading is above the limit.
    #[must_use]
    pub fn is_over(&self) -> bool {
        let over = |l: &(f32, String)| self.speed.target() > l.0;
        self.limit.as_ref().is_some_and(over)
    }
    /// The last speeds, the oldest first and evenly apart.
    #[must_use]
    pub fn with_trace(mut self, speeds: impl IntoIterator<Item = f32>) -> Self {
        self.set_trace(speeds);
        self
    }
    /// Changes the last speeds.
    pub fn set_trace(&mut self, speeds: impl IntoIterator<Item = f32>) {
        self.trace = speeds.into_iter().map(|v| self.inside(v)).collect();
    }
    /// Two lines about the trip, such as "12.4 km" and "32 min · average 23".
    #[must_use]
    pub fn with_trip(mut self, title: impl Into<String>, detail: impl Into<String>) -> Self {
        self.set_trip(title, detail);
        self
    }
    /// Changes the two lines about the trip.
    pub fn set_trip(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        self.trip = (title.into(), detail.into());
    }
    /// The name of the button that starts a new trip.
    #[must_use]
    pub fn with_reset_name(mut self, name: impl Into<String>) -> Self {
        self.reset_name = name.into();
        self
    }
    /// Whether a new trip was asked for since the last call.
    pub fn take_reset(&mut self) -> bool {
        std::mem::take(&mut self.reset)
    }
    fn inside(&self, speed: f32) -> f32 {
        if speed.is_finite() { speed.max(0.) } else { 0. }
    }
    fn number(&self) -> String {
        if self.card.state().has_value() {
            (self.format)(self.speed.value())
        } else {
            "\u{2013}".into()
        }
    }
    fn angle(&self, speed: f32) -> f32 {
        START + SWEEP * (speed / self.top).clamp(0., 1.)
    }
    /// A round distance between two numbers on the dial.
    fn step(&self) -> f32 {
        let raw = self.top / 6.;
        let ten = 10_f32.powf(raw.log10().floor());
        let times = [1., 2., 2.5, 5., 10.];
        let step = times.into_iter().map(|k| k * ten).find(|s| *s >= raw);
        step.unwrap_or(raw)
    }
    fn paint_dial(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let side = r.width.min(r.height);
        let pen = (side * 0.075).max(s.s2);
        let radius = (side - pen) * 0.5;
        // The opening at the bottom leaves room there, so the circle stands a little lower.
        let center = Point::new(r.center().x, r.y + side * 0.5);
        let blue = state.tint(glance_color(t, 0), t);
        let red = state.tint(p.danger, t);
        let more = if t.mode == ThemeMode::Dark {
            0.75
        } else {
            0.45
        };
        let track = p.surface_sunken.mix(p.border_subtle, more);
        let everywhere = r.inflate(pen);
        // Flat where two colors meet, and round at the ends of the whole.
        let line = |c: &mut Canvas<'_>, from: f32, to: f32, ends: [bool; 2], color: Color| {
            if to > from {
                stroke(
                    c,
                    &arc(center, radius, from, to),
                    (pen, false),
                    color,
                    everywhere,
                );
            }
            for (at, round) in [from, to].into_iter().zip(ends) {
                if round {
                    c.fill_circle(add(center, times(toward(at), radius)), pen * 0.5, color);
                }
            }
        };
        line(c, START, START + SWEEP, [true; 2], track);
        let big = side > 170.;
        if big {
            // Numbers inside the ring, and small marks between them.
            let step = self.step();
            let inner = radius - pen * 0.5 - s.s1_5;
            let mut at = 0.;
            while at <= self.top + step * 0.01 {
                for half in [0., 0.5] {
                    let v = at + step * half;
                    if v <= self.top {
                        let way = toward(self.angle(v));
                        let long = if half == 0. { s.s1_5 } else { s.s0_5 };
                        c.draw_line(
                            add(center, times(way, inner)),
                            add(center, times(way, inner - long)),
                            t.border_width(),
                            p.muted.mix(p.surface, 0.3),
                        );
                    }
                }
                let text = (self.format)(at);
                let wide = font::measure_text(&text, a.meta, FontWeight::Regular);
                let middle = add(center, times(toward(self.angle(at)), inner - s.s4 - s.s0_5));
                c.draw_text(
                    &text,
                    Point::new(middle.x - wide.width * 0.5, middle.y - wide.height * 0.5),
                    a.meta,
                    FontWeight::Regular,
                    p.muted,
                );
                at += step;
            }
        }
        let now = self.angle(self.speed.value());
        let limit = self.limit.as_ref().map(|l| self.angle(l.0));
        if state.has_value() && self.speed.value() > 0. {
            let over = limit.filter(|&l| now > l);
            line(c, START, over.unwrap_or(now), [true, over.is_none()], blue);
            if let Some(limit) = over {
                line(c, limit, now, [false, true], red);
            }
        }
        if let Some(at) = limit.filter(|_| state.has_value()) {
            // A gap in the ring with a mark, seen without its color.
            let way = toward(at);
            let (from, to) = (radius - pen * 0.5 - s.s1, radius + pen * 0.5 + s.s0_5);
            let mark = [add(center, times(way, from)), add(center, times(way, to))];
            stroke(c, &mark, (s.s1_5, false), p.surface, everywhere);
            stroke(c, &mark, (t.focus_width, true), red, everywhere);
        }
        let number = self.number();
        let size = (side * 0.3).round();
        let bold = FontWeight::SemiBold;
        let tall = font::line_height(size);
        let y = center.y - tall * 0.56;
        let row = Rect::new(center.x - radius, y, radius * 2., tall);
        line_label(c, row, &number, size, bold, state.ink(t), true);
        let small = if big { a.copy } else { a.meta };
        let row = Rect::new(row.x, y + tall * 0.9, row.width, font::line_height(small));
        line_label(
            c,
            row,
            &self.unit,
            small,
            FontWeight::Regular,
            p.muted,
            true,
        );
    }
    fn paint_trace(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let s = t.spacing;
        if self.trace.len() < 2 || r.height < s.s4 {
            return;
        }
        let state = self.card.state();
        let blue = state.tint(glance_color(t, 0), t);
        let most = self.trace.iter().fold(self.top * 0.25, |m, v| m.max(*v));
        let most = self.limit.as_ref().map_or(most, |l| most.max(l.0)) * 1.1;
        let (floor, end) = (r.bottom(), r.right() - s.s2);
        let y = |v: f32| floor - (r.height - s.s2) * (v / most).min(1.);
        let step = (end - r.x) / (self.trace.len() - 1) as f32;
        let points = self.trace.iter().enumerate();
        let points: Vec<_> = points
            .map(|(i, v)| Point::new(r.x + step * i as f32, y(*v)))
            .collect();
        let line = smooth(&points);
        area(c, &line, floor, blue);
        if let Some((limit, _)) = &self.limit {
            let at = y(*limit);
            let across = Line::new([Point::new(r.x, at), Point::new(end, at)]);
            let color = state.tint(p.danger, t).with_opacity(0.7);
            dashes(c, &across, (t.border_width(), s.s0_5, s.s1), color);
        }
        stroke(c, &line, (t.focus_width, true), blue, r);
        // The round end of the line stands a little out.
        let whole = Rect::new(r.x - s.s0_5, r.y, r.width + s.s0_5, r.height + s.s0_5);
        GlanceFade::new(GlanceEdge::Left, s.s0_5, r.width * 0.3).paint(c, whole, p.surface);
        if let Some(&last) = line.last() {
            c.fill_circle(last, s.s1_5 + t.border_width(), p.surface);
            c.fill_circle(last, s.s1, blue);
        }
    }
    /// The limit, with a warning when it is passed. Returns its width.
    fn paint_limit(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let Some((_, words)) = self.limit.as_ref().filter(|_| self.card.state().is_live()) else {
            return;
        };
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let over = self.is_over();
        let weight = FontWeight::Medium;
        let icon = if over { a.meta + s.s1 } else { 0. };
        let wide = font::measure_text(words, a.meta, weight).width.ceil() + 1.;
        let wide = wide.min(r.width - icon);
        let x = r.center().x - (wide + icon) * 0.5;
        let ink = if over { p.danger } else { p.muted };
        if over {
            let y = r.center().y - a.meta * 0.5;
            let at = Rect::new(x, y, a.meta, a.meta);
            draw_icon(c, at, IconName::Warning, t.input_border_width(), ink);
        }
        let row = Rect::new(x + icon, r.y, wide, r.height);
        line_label(c, row, words, a.meta, weight, ink, false);
    }
}
impl Widget for SpeedTrip {
    fn id(&self) -> WidgetId {
        self.strip.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(bounds, ctx);
        let words = self.card.content(t);
        let places = self.card.places(t);
        let line = font::line_height;
        self.strip.start();
        self.button = Rect::ZERO;
        let (dial, trace, title, detail);
        match size {
            GlanceSize::Small => {
                let side = words.width.min(words.height + s.s2);
                dial = Rect::new(bounds.center().x - side * 0.5, words.y + s.s0_5, side, side);
                trace = Rect::new(words.x, words.bottom(), words.width, 0.);
                title = Rect::ZERO;
                detail = Rect::new(
                    words.x,
                    words.bottom() - line(a.meta) + s.s0_5,
                    words.width,
                    line(a.meta),
                );
            }
            GlanceSize::Medium => {
                let side = words.height;
                dial = Rect::new(words.x, words.y, side, side);
                let x = dial.right() + s.s5;
                let width = words.right() - x;
                detail = Rect::new(x, words.bottom() - line(a.meta), width, line(a.meta));
                title = Rect::new(x, detail.y - line(a.heading), width, line(a.heading));
                let height = (title.y - words.y - s.s2).max(0.);
                trace = Rect::new(x, words.y, width, height);
            }
            GlanceSize::Large => {
                title = places.title;
                detail = places.detail;
                let bottom = title.y - s.s4;
                let low = s.s8 + s.s6;
                let side = (bottom - low - words.y).min(words.width);
                dial = Rect::new(words.center().x - side * 0.5, words.y, side, side);
                let y = dial.bottom() - s.s2;
                trace = Rect::new(words.x, y, words.width, bottom - y);
                let side = ctx.control_height().max(t.control_heights.lg);
                let y = (title.y + detail.bottom() - side) * 0.5;
                self.button = Rect::new(words.right() - side, y, side, side);
            }
        }
        for (key, place) in [
            (DIAL, dial),
            (TRACE, trace),
            (TITLE, title),
            (DETAIL, detail),
        ] {
            self.card.part(key, place, ctx);
        }
        self.strip
            .add(RESET, &self.reset_name.clone(), self.button, None, false);
        let state = self.card.state();
        let speed = if state.has_value() {
            format!("{} {}", (self.format)(self.speed.target()), self.unit)
        } else {
            String::new()
        };
        let limit = self.limit.as_ref().map_or("", |l| &l.1);
        let said = spoken([
            &speed,
            limit,
            &self.trip.0,
            &self.trip.1,
            state.words().unwrap_or(""),
        ]);
        let p = &t.palette;
        LayoutNode::new(self.id(), &self.title, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(spoken([self.title.as_str()]))
                    .described(said),
            )
            .with_contrast(p.muted, p.surface, false)
            .with_contrast(p.danger, p.surface, false)
            .with_children(self.strip.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let state = self.card.state();
        let size = self.card.size();
        let trace = self.card.drawn(TRACE);
        self.paint_trace(c, trace, t);
        let dial = self.card.drawn(DIAL);
        self.paint_dial(c, dial, t);
        let detail = self.card.drawn(DETAIL);
        // The opening of the dial has room for the limit.
        let tall = font::line_height(a.meta);
        let gap = Rect::new(
            dial.x + dial.width * 0.2,
            dial.bottom() - tall - dial.height * 0.03,
            dial.width * 0.6,
            tall,
        );
        if size == GlanceSize::Small && !state.is_live() {
            let words = state.words().unwrap_or("");
            let icon = a.meta + t.spacing.s1;
            let wide = font::measure_text(words, a.meta, FontWeight::Regular)
                .width
                .ceil();
            let wide = (wide + icon + 1.).min(detail.width);
            let row = Rect::new(
                detail.center().x - wide * 0.5,
                detail.y,
                wide,
                detail.height,
            );
            self.card.paint_detail(c, row, "", a.meta, p.muted, t);
            c.pop_clip();
            return;
        }
        self.paint_limit(c, gap, t);
        if size == GlanceSize::Small {
            c.pop_clip();
            return;
        }
        let shown = self.card.arrival();
        let title = self.card.drawn(TITLE);
        let bold = FontWeight::SemiBold;
        let ink = state.ink(t).with_opacity(shown);
        line_label(c, title, &self.trip.0, a.heading, bold, ink, false);
        let tall = if size == GlanceSize::Large {
            a.copy
        } else {
            a.meta
        };
        let ink = p.muted.with_opacity(shown);
        self.card
            .paint_detail(c, detail, &self.trip.1, tall, ink, t);
        if !self.button.is_empty() {
            let button = (RESET, self.button, IconName::Refresh);
            paint_round(c, &self.strip, button, None, ctx);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.speed.is_moving()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            self.card.advance(*dt_ms, &ctx.theme.motion);
            self.speed.advance(*dt_ms, &ctx.theme.motion);
            return EventResponse {
                needs_repaint: true,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let result = self.strip.handle_event(e, ctx);
        if self.strip.take_action().is_some() {
            self.reset = true;
        }
        result
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.strip.key_of(id).is_some() && *action == AccessAction::Press {
            self.reset = true;
            return EventResponse::HANDLED_REPAINT;
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
