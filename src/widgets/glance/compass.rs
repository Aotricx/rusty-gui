//! Which way one looks, and which way to turn.
use super::{line::*, *};
use crate::AccessAction;

const DIAL: usize = 0;
const ARROW: usize = 1;
const TITLE: usize = 2;
const DETAIL: usize = 3;
const HOLD: &str = "hold";

/// The words of a [`CompassCard`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompassWords {
    /// Spoken name of the card.
    pub name: String,
    /// The eight directions in short, from north to north-west. The dial shows the first letters
    /// of north, east, south and west as they are given here.
    pub short: [String; 8],
    /// The eight directions in full, for screen readers and as a title.
    pub full: [String; 8],
    /// After the degrees to turn, such as "24° left".
    pub left: String,
    /// After the degrees to turn.
    pub right: String,
    /// Instead of degrees, when there is nothing to turn.
    pub ahead: String,
    /// In front of a direction that is held.
    pub holding: String,
    /// Name of the button that holds the direction.
    pub hold: String,
}
impl Default for CompassWords {
    fn default() -> Self {
        let full = [
            "North",
            "North-east",
            "East",
            "South-east",
            "South",
            "South-west",
            "West",
            "North-west",
        ];
        Self {
            name: "Compass".into(),
            short: ["N", "NE", "E", "SE", "S", "SW", "W", "NW"].map(Into::into),
            full: full.map(Into::into),
            left: "left".into(),
            right: "right".into(),
            ahead: "Straight ahead".into(),
            holding: "Hold".into(),
            hold: "Hold this direction".into(),
        }
    }
}

/// A compass whose dial turns under a fixed mark, with a place to find and a direction to hold.
///
/// The letters stay upright. An arc on the rim shows how far to turn and to which side.
pub struct CompassCard {
    card: GlanceCard,
    strip: ActionStrip,
    words: CompassWords,
    heading: f32,
    shown: f32,
    target: Option<(f32, String, String)>,
    position: String,
    held: Option<f32>,
    changed: bool,
    button: Rect,
}
impl CompassCard {
    /// A compass that looks toward `degrees`, clockwise from north.
    pub fn new(degrees: f32) -> Self {
        let heading = around(degrees);
        Self {
            card: GlanceCard::new(),
            strip: ActionStrip::new(),
            words: CompassWords::default(),
            heading,
            shown: heading,
            target: None,
            position: String::new(),
            held: None,
            changed: false,
            button: Rect::ZERO,
        }
    }
    glance_accessors!();
    /// Sets the words of your language.
    #[must_use]
    pub fn with_words(mut self, words: CompassWords) -> Self {
        self.words = words;
        self
    }
    /// Turns toward `degrees`, clockwise from north. The dial follows softly on the shorter way.
    pub fn set_heading(&mut self, degrees: f32) {
        self.heading = around(degrees);
    }
    /// The heading that was last set, from 0 to 360.
    #[must_use]
    pub fn heading(&self) -> f32 {
        self.heading
    }
    /// A place to find: its direction from here in degrees, its name, and more about it, such as
    /// how far it is.
    #[must_use]
    pub fn with_target(
        mut self,
        degrees: f32,
        name: impl Into<String>,
        about: impl Into<String>,
    ) -> Self {
        self.set_target(Some((degrees, name.into(), about.into())));
        self
    }
    /// Changes or removes the place to find.
    pub fn set_target(&mut self, target: Option<(f32, String, String)>) {
        self.target = target.map(|(degrees, name, about)| (around(degrees), name, about));
    }
    /// Where you are, such as the height or the coordinates. It stands under the direction while
    /// there is nothing to find or to hold.
    #[must_use]
    pub fn with_position(mut self, words: impl Into<String>) -> Self {
        self.set_position(words);
        self
    }
    /// Changes where you are.
    pub fn set_position(&mut self, words: impl Into<String>) {
        self.position = words.into();
    }
    /// Holds a direction, or lets go with `None`. The card then shows how far you are off it,
    /// in place of the way to the target.
    pub fn set_held(&mut self, degrees: Option<f32>) {
        self.held = degrees.map(around);
    }
    /// The direction that is held.
    #[must_use]
    pub fn held(&self) -> Option<f32> {
        self.held
    }
    /// Whether the person held a direction or let it go since the last call.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// How far to turn, in degrees: to the right above zero, to the left below.
    #[must_use]
    pub fn turn(&self) -> Option<f32> {
        self.aim().map(|aim| shortest(self.heading, aim))
    }
    fn aim(&self) -> Option<f32> {
        self.held.or(self.target.as_ref().map(|t| t.0))
    }
    fn toggle(&mut self) {
        self.held = match self.held {
            Some(_) => None,
            None => Some(self.heading),
        };
        self.changed = true;
    }
    fn turn_words(&self) -> String {
        let turn = self.turn().unwrap_or_default().round();
        if turn.abs() < 3. {
            return self.words.ahead.clone();
        }
        let side = if turn < 0. {
            &self.words.left
        } else {
            &self.words.right
        };
        format!("{:.0}° {side}", turn.abs())
    }
    fn lines(&self) -> (String, String) {
        if let Some(held) = self.held {
            let short = &self.words.short[eighth(held)];
            let first = format!("{} {} {short}", self.words.holding, degrees(held));
            return (first, self.turn_words());
        }
        if let Some((_, name, about)) = &self.target {
            let gap = if about.is_empty() { "" } else { "  ·  " };
            return (name.clone(), format!("{}{gap}{about}", self.turn_words()));
        }
        (
            self.words.full[eighth(self.heading)].clone(),
            self.position.clone(),
        )
    }
    fn paint_dial(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let has = state.has_value();
        let side = r.width.min(r.height);
        let center = r.center();
        let radius = side * 0.5;
        let big = side > 170.;
        let blue = state.tint(glance_color(t, 0), t);
        let red = state.tint(p.danger, t);
        let band = if t.mode == ThemeMode::Dark {
            p.surface_sunken
        } else {
            p.surface_sunken.mix(p.border_subtle, 0.12)
        };
        let shown = if has { self.shown } else { 0. };
        c.fill_circle(center, radius, band);
        c.fill_circle(center, radius * if big { 0.56 } else { 0.53 }, p.surface);
        let polar = |angle: f32, far: f32| add(center, times(toward(angle), far));
        let rim = radius - if big { s.s1_5 } else { s.s1 };
        // Marks grow toward the top, as under a lens.
        let every = if big { 5 } else { 10 };
        for mark in (0..360).step_by(every) {
            let off = shortest(shown, mark as f32);
            let lens = (-(off / 24.) * (off / 24.)).exp();
            let main = mark % 30 == 0;
            let long = side * if main { 0.04 } else { 0.026 } * (1. + 0.5 * lens);
            let north = mark == 0;
            let ink = if north {
                red
            } else {
                p.muted.mix(p.text, lens)
            };
            let ink = band.mix(ink, if main { 0.85 } else { 0.4 + 0.45 * lens });
            let wide = if main { 1.5 } else { 1. } * t.border_width();
            let angle = off.to_radians();
            let line = [polar(angle, rim), polar(angle, rim - long)];
            stroke(c, &line, (wide, false), ink, r);
        }
        // Letters and numbers stay upright.
        let middle = radius * if big { 0.735 } else { 0.7 };
        for i in 0..12 {
            let at = i as f32 * 30.;
            let place = polar(shortest(shown, at).to_radians(), middle);
            let mut write = |text: &str, size: f32, weight: FontWeight, ink: Color| {
                let wide = font::measure_text(text, size, weight);
                let corner = Point::new(place.x - wide.width * 0.5, place.y - wide.height * 0.5);
                c.draw_text(text, corner, size, weight, ink);
            };
            if i % 3 == 0 {
                let letter = &self.words.short[i / 3 * 2];
                let size = if big { a.heading } else { a.copy };
                let ink = if i == 0 { red } else { state.ink(t) };
                write(letter, size, FontWeight::SemiBold, ink);
            } else if big {
                write(&(i * 30).to_string(), a.meta, FontWeight::Regular, p.muted);
            }
        }
        // How far to turn, along the rim.
        let on_rim = radius - s.s0_5;
        if let Some(aim) = self.aim().filter(|_| has) {
            let turn = shortest(self.shown, aim).to_radians();
            let pen = s.s1;
            let (from, to) = (turn.min(0.), turn.max(0.));
            let line = arc(center, on_rim, from, to);
            stroke(c, &line, (pen, true), blue, r.inflate(pen));
            let at = polar(turn, on_rim);
            let dot = if big { s.s2 } else { s.s1_5 };
            c.fill_circle(at, dot + t.focus_width, p.surface);
            c.fill_circle(at, dot, blue);
        }
        // The fixed mark at the top.
        let wide = if big { s.s1_5 } else { s.s1 };
        let mark = [polar(0., radius + s.s0_5), polar(0., rim - side * 0.045)];
        let near = r.inflate(s.s2);
        stroke(c, &mark, (wide + t.focus_width * 2., true), p.surface, near);
        stroke(c, &mark, (wide, true), state.ink(t), near);
        // The heading.
        let bold = FontWeight::SemiBold;
        let number = if has {
            degrees(self.shown)
        } else {
            "\u{2013}".into()
        };
        let room = radius * 1.;
        let size = (side * 0.19).round();
        let size = fitted(&number, [size, size * 0.85], bold, room);
        let tall = font::line_height(size);
        let small = if big { a.copy } else { a.meta };
        let low = font::line_height(small);
        let y = center.y - (tall + low) * 0.5;
        // The sign for degrees hangs over, so that the digits stand in the middle.
        let digits = number.trim_end_matches('°');
        let row = Rect::new(center.x - radius, y, radius * 2., tall);
        line_label(c, row, digits, size, bold, state.ink(t), true);
        if has {
            let used = font::measure_text(digits, size, bold).width;
            let sign = size * 0.66;
            let row = Rect::new(center.x + used * 0.5, y + size * 0.1, size, sign * 1.3);
            line_label(c, row, "°", sign, FontWeight::Medium, p.muted, false);
            let row = Rect::new(center.x - radius, y + tall, radius * 2., low);
            let short = &self.words.short[eighth(self.shown)];
            line_label(c, row, short, small, FontWeight::Medium, p.muted, true);
        }
    }
    /// The way to turn as an arrow on a round field.
    fn paint_arrow(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let Some(aim) = self.aim().filter(|_| !r.is_empty()) else {
            return;
        };
        let p = &t.palette;
        let state = self.card.state();
        let blue = state.tint(glance_color(t, 0), t);
        let shown = self.card.arrival();
        let size = r.width * 0.25;
        c.fill_circle(r.center(), r.width * 0.5, p.surface.mix(blue, 0.15 * shown));
        if !state.has_value() {
            return;
        }
        let turn = shortest(self.shown, aim).to_radians();
        let arrow = [(0., -1.05), (0.82, 0.86), (0., 0.44), (-0.82, 0.86)].map(|(x, y)| {
            let q = Point::new(x * size, y * size);
            add(r.center(), rotated(q, turn))
        });
        let shape = soft_shape(&arrow, t.spacing.s0_5);
        c.fill_polygon(&shape, blue.with_opacity(shown));
    }
}
fn around(degrees: f32) -> f32 {
    if degrees.is_finite() {
        degrees.rem_euclid(360.)
    } else {
        0.
    }
}
/// Degrees from one direction to another on the shorter way, from -180 to 180.
fn shortest(from: f32, to: f32) -> f32 {
    (to - from + 180.).rem_euclid(360.) - 180.
}
/// Which of the eight directions is nearest.
fn eighth(degrees: f32) -> usize {
    (around(degrees) / 45.).round() as usize % 8
}
fn degrees(value: f32) -> String {
    format!("{}°", around(value).round() as i32 % 360)
}
impl Widget for CompassCard {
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
        let has_words = self.card.state().words().is_some();
        let (dial, arrow, detail);
        let mut title;
        match size {
            GlanceSize::Small => {
                let low = line(a.meta);
                detail = Rect::new(words.x, words.bottom() - low, words.width, low);
                title = Rect::ZERO;
                let room = words.height - if has_words { low + s.s1_5 } else { 0. };
                let side = words.width.min(room);
                let x = bounds.center().x - side * 0.5;
                let y = words.y + (room - side) * 0.5 + if has_words { 0. } else { s.s0_5 };
                dial = Rect::new(x, y, side, side);
                arrow = Rect::ZERO;
            }
            GlanceSize::Medium => {
                let side = words.height;
                dial = Rect::new(words.x, words.y, side, side);
                let x = dial.right() + s.s6;
                let width = words.right() - x;
                let side = if self.aim().is_some() {
                    s.s8 + s.s3
                } else {
                    0.
                };
                let gap = if side > 0. { s.s3 } else { 0. };
                let tall = side + gap + line(a.heading) + line(a.copy);
                let y = words.center().y - tall * 0.5;
                arrow = Rect::new(x, y, side, side);
                title = Rect::new(x, y + side + gap, width, line(a.heading));
                detail = Rect::new(x, title.bottom(), width, line(a.copy));
            }
            GlanceSize::Large => {
                let side = ctx.control_height().max(t.control_heights.lg);
                let top = places.title.y;
                let tall = places.detail.bottom() - top;
                let y = top + (tall - side) * 0.5;
                self.button = Rect::new(words.right() - side, y, side, side);
                let used = if self.aim().is_some() {
                    s.s8 + s.s2
                } else {
                    0.
                };
                arrow = Rect::new(words.x, top + (tall - used) * 0.5, used, used);
                let x = words.x + if used > 0. { used + s.s3 } else { 0. };
                let width = (self.button.x - s.s2 - x).max(0.);
                title = Rect::new(x, top, width, places.title.height);
                detail = Rect::new(x, places.detail.y, width, places.detail.height);
                let side = (top - s.s5 - words.y).min(words.width);
                dial = Rect::new(words.center().x - side * 0.5, words.y + s.s1, side, side);
            }
        }
        // A title without a second line stands in the middle of both.
        if self.lines().1.is_empty() && !has_words && size != GlanceSize::Small {
            title.y += detail.height * 0.5;
        }
        for (key, place) in [
            (DIAL, dial),
            (ARROW, arrow),
            (TITLE, title),
            (DETAIL, detail),
        ] {
            self.card.part(key, place, ctx);
        }
        let hold = self.words.hold.clone();
        self.strip
            .add(HOLD, &hold, self.button, None, self.held.is_some());
        let state = self.card.state();
        let now = format!(
            "{}, {}",
            degrees(self.heading),
            self.words.full[eighth(self.heading)]
        );
        let (first, second) = self.lines();
        let mut said = Vec::new();
        if state.has_value() {
            said.push(now.as_str());
            if self.aim().is_some() {
                said.push(first.as_str());
            }
            said.push(&second);
        }
        said.extend(state.words());
        let p = &t.palette;
        LayoutNode::new(self.id(), &self.words.name, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(spoken([self.words.name.as_str()]))
                    .described(spoken(said)),
            )
            .with_contrast(p.muted, p.surface_sunken, false)
            .with_contrast(p.danger, p.surface_sunken, false)
            .with_children(self.strip.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let state = self.card.state();
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        self.paint_dial(c, self.card.drawn(DIAL), t);
        self.paint_arrow(c, self.card.drawn(ARROW), t);
        let (title, detail) = (self.card.drawn(TITLE), self.card.drawn(DETAIL));
        let (first, second) = self.lines();
        if self.card.size() == GlanceSize::Small {
            if state.words().is_some() {
                let size = t.type_scale.meta;
                self.card
                    .paint_detail(c, detail, "", size, t.palette.muted, t);
            }
        } else {
            let first = if state.has_value() || self.target.is_some() {
                first.as_str()
            } else {
                "\u{2013}"
            };
            self.card
                .paint_words(c, (title, detail), (first, &second), t);
        }
        if !self.button.is_empty() {
            let blue = state.tint(glance_color(t, 0), t);
            let strong = self.held.map(|_| blue);
            let button = (HOLD, self.button, IconName::Lock);
            paint_round(c, &self.strip, button, strong, ctx);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.shown != self.heading
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            let motion = &ctx.theme.motion;
            self.card.advance(*dt_ms, motion);
            let left = shortest(self.heading, self.shown) * lag(*dt_ms, motion);
            self.shown = if left.abs() < 0.05 {
                self.heading
            } else {
                around(self.heading + left)
            };
            return EventResponse {
                needs_repaint: true,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let result = self.strip.handle_event(e, ctx);
        if self.strip.take_action().is_some() {
            self.toggle();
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
            self.toggle();
            return EventResponse::HANDLED_REPAINT;
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
