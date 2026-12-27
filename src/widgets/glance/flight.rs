//! A flight: how long until the next thing, where it is, and what one has to know.
use super::{line::*, *};
use crate::{AccessAction, LivePoliteness};

const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const START: usize = 3;
const END: usize = 4;
const REMIND: &str = "remind";
/// How far the ends of the way lie from the top of the globe, in the smaller sizes.
const MEDIUM_LEAN: f32 = 0.47;

/// A flight between two places: a globe with the way in an arc, the time until the next thing,
/// and in the large size the facts for the trip and a reminder.
///
/// The plane glides along the arc as your app reports how far it is.
pub struct FlightCard {
    card: GlanceCard,
    strip: ActionStrip,
    title: String,
    from: (String, String),
    to: (String, String),
    headline: (String, String),
    facts: Vec<(String, String)>,
    progress: Glide,
    reminder: Option<(String, bool)>,
    asked: Option<bool>,
    button: Rect,
    live: (WidgetId, WidgetId),
}
impl FlightCard {
    /// A flight, each end with its place and its time as they are shown.
    pub fn new(from: (&str, &str), to: (&str, &str)) -> Self {
        let own = |(place, time): (&str, &str)| (place.to_owned(), time.to_owned());
        Self {
            card: GlanceCard::new(),
            strip: ActionStrip::new(),
            title: "Flight".into(),
            from: own(from),
            to: own(to),
            headline: Default::default(),
            facts: Vec::new(),
            progress: Glide::default(),
            reminder: None,
            asked: None,
            button: Rect::ZERO,
            live: (WidgetId::next(), WidgetId::next()),
        }
    }
    glance_accessors!();
    /// The name of the card for screen readers, such as the number of the flight.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// What comes next, such as "24 min" and "until boarding".
    #[must_use]
    pub fn with_headline(mut self, time: impl Into<String>, what: impl Into<String>) -> Self {
        self.set_headline(time, what);
        self
    }
    /// Changes what comes next.
    pub fn set_headline(&mut self, time: impl Into<String>, what: impl Into<String>) {
        self.headline = (time.into(), what.into());
    }
    /// Names and values to know on the way, the most important first, such as "Gate" and "B12".
    /// Medium shows two of them and Large three.
    #[must_use]
    pub fn with_facts<N: Into<String>, V: Into<String>>(
        mut self,
        facts: impl IntoIterator<Item = (N, V)>,
    ) -> Self {
        self.facts = facts
            .into_iter()
            .map(|(n, v)| (n.into(), v.into()))
            .collect();
        self
    }
    /// Changes the value of the fact called `name`, for example a new gate.
    pub fn set_fact(&mut self, name: &str, value: impl Into<String>) {
        if let Some(fact) = self.facts.iter_mut().find(|f| f.0 == name) {
            fact.1 = value.into();
        }
    }
    /// How much of the way is done at the start, from 0 to 1.
    #[must_use]
    pub fn with_progress(mut self, part: f32) -> Self {
        self.progress = Glide::at(inside(part));
        self
    }
    /// How much of the way is done, from 0 to 1. The plane glides there in a second.
    pub fn set_progress(&mut self, part: f32) {
        let to = inside(part);
        if to != self.progress.target() {
            self.progress.go(to, 1000.);
        }
    }
    /// The part of the way that was last set.
    #[must_use]
    pub fn progress(&self) -> f32 {
        self.progress.target()
    }
    /// Adds a bell to the large size, with its name and whether it is on.
    #[must_use]
    pub fn with_reminder(mut self, name: impl Into<String>, on: bool) -> Self {
        self.reminder = Some((name.into(), on));
        self
    }
    /// The new state of the bell, once after it was pressed.
    pub fn take_reminder(&mut self) -> Option<bool> {
        self.asked.take()
    }
    fn toggle(&mut self) {
        if let Some((_, on)) = &mut self.reminder {
            *on = !*on;
            self.asked = Some(*on);
        }
    }
    fn fact(&self, i: usize) -> Option<String> {
        let (name, value) = self.facts.get(i)?;
        Some(format!("{name} {value}").trim().to_owned())
    }
    fn paint_sky(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let s = t.spacing;
        let state = self.card.state();
        let size = self.card.size();
        let blue = state.tint(glance_color(t, 0), t);
        let progress = self.progress.value();
        let radius = r.width * 0.78;
        let top = match size {
            GlanceSize::Small => 0.5,
            GlanceSize::Medium => 0.44,
            GlanceSize::Large => 0.5,
        };
        let center = Point::new(r.center().x, r.y + r.height * top + radius);
        let lean = if size == GlanceSize::Large {
            0.5
        } else {
            MEDIUM_LEAN
        };
        // Air around the globe, thinner with every step, and the globe.
        let air = r.height * 0.13;
        for i in 0..12 {
            let more = air * (12 - i) as f32 / 12.;
            let part = (i + 1) as f32 / 12.;
            c.fill_circle(
                center,
                radius + more,
                p.surface.mix(blue, 0.13 * part * part),
            );
        }
        let land = p.surface_sunken.mix(blue, 0.05);
        c.fill_circle(center, radius, land);
        paint_land(c, r, (center, radius), lean, p.muted.mix(blue, 0.3));
        let end = |side: f32| {
            Point::new(
                center.x + radius * 0.96 * lean.sin() * side,
                center.y - radius * 0.96 * lean.cos(),
            )
        };
        let (from, to) = (end(-1.), end(1.));
        let bow = |lift: f32| {
            Line::new((0..=48).map(|i| {
                let k = i as f32 / 48.;
                Point::new(
                    from.x + (to.x - from.x) * k,
                    from.y - lift * 4. * k * (1. - k),
                )
            }))
        };
        // The way over the ground, and the way through the air.
        let lift = r.height
            * if size == GlanceSize::Medium {
                0.44
            } else {
                0.36
            };
        let ground = bow(lift * 0.3);
        let shadow = p.muted.with_opacity(0.35);
        dashes(c, &ground, (t.border_width(), s.s0_5, s.s1), shadow);
        let way = bow(lift);
        let pen = if size == GlanceSize::Small { 3. } else { 4. } * t.border_width();
        let here = way.length() * progress;
        let has = state.has_value();
        let pale = land.mix(blue, 0.35);
        stroke(c, &way.points, (pen, true), pale, r);
        if has && here > 0. {
            stroke(c, &way.between(0., here), (pen, true), blue, r);
        }
        for (at, done) in [(from, true), (to, progress >= 1.)] {
            let edge = t.focus_width;
            c.fill_circle(at, s.s1_5 + edge, p.surface);
            c.fill_circle(at, s.s1_5, if has { blue } else { pale });
            if !done || !has {
                c.fill_circle(at, s.s1_5 - edge, p.surface);
            }
        }
        if !has {
            return;
        }
        let (at, ahead) = way.place(here);
        let angle = ahead.x.atan2(-ahead.y);
        let scale = if size == GlanceSize::Small {
            s.s4
        } else {
            s.s5
        };
        c.fill_circle(at, scale + s.s1, blue.with_alpha(0.14));
        let half = [
            (0.1, -0.88),
            (0.14, -0.3),
            (0.98, 0.3),
            (0.98, 0.48),
            (0.14, 0.2),
            (0.1, 0.62),
            (0.38, 0.84),
            (0.38, 0.98),
        ];
        let mut plane = vec![(0., -1.05)];
        plane.extend(half);
        plane.push((0., 0.88));
        plane.extend(half.iter().rev().map(|(x, y)| (-x, *y)));
        let plane: Vec<_> = plane
            .into_iter()
            .map(|(x, y)| {
                let q = Point::new(x * scale * 0.8, y * scale * 0.8);
                add(at, rotated(q, angle))
            })
            .collect();
        let mut around = plane.clone();
        around.extend(plane.iter().take(2));
        c.fill_polygon(&ribbon(&around, t.focus_width * 2.2, true), p.surface);
        c.fill_polygon(&plane, blue);
    }
}
/// Invented land as rows of dots on the globe, one coast under each end of the way.
fn paint_land(
    c: &mut Canvas<'_>,
    r: Rect,
    (center, radius): (Point, f32),
    lean: f32,
    ink: crate::Color,
) {
    let (sin, cos) = 0.35_f32.sin_cos();
    let gap = (r.width * 0.026).clamp(4.5, 7.5);
    let step = gap / radius;
    let rows = (1.3 / step) as i32;
    for row in -rows / 4..rows {
        let lat = row as f32 * step;
        // As many dots in a row as keep the same distance everywhere.
        let count = (std::f32::consts::TAU * lat.cos() / step).round().max(1.);
        let apart = std::f32::consts::TAU / count;
        let half = (1.4 / apart) as i32;
        for i in -half..=half {
            let lon = i as f32 * apart;
            let (x, y, z) = (lat.cos() * lon.sin(), lat.sin(), lat.cos() * lon.cos());
            let front = y * sin + z * cos;
            let high = y * cos - z * sin;
            let at = Point::new(center.x + radius * x, center.y - radius * high);
            if front > 0.05 && r.contains(at) && is_land(x / lean.sin(), high) {
                let near = (front * 2.2).min(1.);
                let dot = gap * 0.27 * (0.55 + 0.45 * near);
                c.fill_circle(at, dot, ink.with_opacity(0.42 * near));
            }
        }
    }
}
/// Whether there is land at a place of the invented globe: `across` is -1 and 1 at the ends of
/// the way, `high` goes from the middle of the globe to its top.
fn is_land(across: f32, high: f32) -> bool {
    let coast = 0.1 * (high * 23.).sin() + 0.06 * (high * 51. + across * 4.).sin();
    let island = (across - 0.12) * 1.1 + 0.06 * (high * 60.).sin();
    let below = (high - 0.7) * 6.5 + 0.12 * (across * 14.).sin();
    across < -0.62 + coast
        || across > 0.7 + 0.12 * (high * 19. + 1.).sin() - 0.5 * coast
        || island * island + below * below < 0.05
}
fn inside(part: f32) -> f32 {
    if part.is_finite() {
        part.clamp(0., 1.)
    } else {
        0.
    }
}
impl Widget for FlightCard {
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
        let line = font::line_height;
        self.strip.start();
        self.button = Rect::ZERO;
        let area = bounds.inset(Insets::all(GlanceCard::margin(t)));
        let (picture, title, detail);
        let (mut start, mut end) = (Rect::ZERO, Rect::ZERO);
        match size {
            GlanceSize::Small => {
                detail = Rect::new(
                    words.x,
                    words.bottom() - line(a.meta),
                    words.width,
                    line(a.meta),
                );
                let tall = line(a.heading);
                title = Rect::new(words.x, detail.y - tall, words.width, tall);
                picture = Rect::new(area.x, area.y, area.width, title.y - area.y);
            }
            GlanceSize::Medium => {
                let width = (words.width * 0.42).round();
                title = Rect::new(words.x, words.y, width, line(a.display));
                detail = Rect::new(words.x, title.bottom(), width, line(a.copy));
                let x = words.x + width;
                picture = Rect::new(x, area.y, area.right() - x, area.height);
                let y = words.bottom() - line(a.meta);
                // The times stand under the ends of the way.
                let half = picture.width * 0.3;
                let away = picture.width * 0.78 * 0.96 * MEDIUM_LEAN.sin();
                let under = |x: f32| Rect::new(x - half * 0.5, y, half, line(a.meta));
                start = under(picture.center().x - away);
                end = under(picture.center().x + away);
            }
            GlanceSize::Large => {
                let facts = line(a.meta) + line(a.copy_lg);
                let ends = line(a.heading) + line(a.copy);
                let y = words.bottom() - facts - s.s6 - ends;
                picture = Rect::new(area.x, area.y, area.width, y - area.y - s.s1);
                let width = (words.width * 0.7).round();
                title = Rect::new(words.x, words.y, width, line(a.display));
                detail = Rect::new(words.x, title.bottom(), width, line(a.copy));
                let half = (words.width - s.s4) * 0.5;
                start = Rect::new(words.x, y, half, ends);
                end = Rect::new(words.right() - half, y, half, ends);
                if let Some((name, on)) = &self.reminder {
                    let side = ctx.control_height().max(t.control_heights.lg);
                    let at = Rect::new(area.right() - side - s.s1, area.y + s.s1, side, side);
                    self.button = at;
                    self.strip.add(REMIND, name, at, None, *on);
                }
            }
        }
        for (key, place) in [
            (PICTURE, picture),
            (TITLE, title),
            (DETAIL, detail),
            (START, start),
            (END, end),
        ] {
            self.card.part(key, place, ctx);
        }
        let state = self.card.state();
        let facts: Vec<_> = (0..self.facts.len()).filter_map(|i| self.fact(i)).collect();
        let mut said = vec![self.from.0.as_str(), &self.from.1, &self.to.0, &self.to.1];
        said.extend(state.words());
        let p = &t.palette;
        let mut children = self.strip.nodes();
        let headline = spoken([self.headline.0.as_str(), &self.headline.1]);
        if !headline.is_empty() && state.has_value() {
            children.push(
                LayoutNode::new(self.live.0, &headline, WidgetRole::Text, title)
                    .with_semantics(Semantics::new(AccessRole::StaticText).named(&headline)),
            );
        }
        // A new gate is worth an announcement, one minute less is not.
        let news = spoken(facts.iter().map(String::as_str));
        if !news.is_empty() {
            children.push(
                LayoutNode::new(self.live.1, &news, WidgetRole::Text, detail).with_semantics(
                    Semantics::new(AccessRole::StaticText)
                        .named(&news)
                        .live(LivePoliteness::Polite),
                ),
            );
        }
        LayoutNode::new(self.id(), &self.title, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(spoken([self.title.as_str()]))
                    .described(spoken(said)),
            )
            .with_contrast(p.muted, p.surface, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let state = self.card.state();
        let size = self.card.size();
        self.card.paint_card(c, t);
        let picture = self.card.drawn(PICTURE);
        let low = picture.height
            * match size {
                GlanceSize::Small => 0.2,
                GlanceSize::Medium => 0.42,
                GlanceSize::Large => 0.3,
            };
        let hidden = if size == GlanceSize::Medium {
            low * 0.4
        } else {
            0.
        };
        let side = picture.width
            * if size == GlanceSize::Medium {
                0.16
            } else {
                0.1
            };
        let fades = [
            GlanceFade::new(GlanceEdge::Bottom, hidden, low),
            GlanceFade::new(GlanceEdge::Left, 0., side),
            GlanceFade::new(GlanceEdge::Right, 0., side),
        ];
        self.card
            .paint_picture(c, picture, fades, t, |c, r| self.paint_sky(c, r, t));
        let shown = self.card.arrival();
        let bold = FontWeight::SemiBold;
        let (tall, low) = if size == GlanceSize::Small {
            (a.heading, a.meta)
        } else {
            (a.display, a.copy)
        };
        let title = self.card.drawn(TITLE);
        // A long time is written smaller before it would be cut.
        let fits =
            |size: f32| font::measure_text(&self.headline.0, size, bold).width <= title.width;
        let tall = [tall, a.heading]
            .into_iter()
            .find(|size| *size <= tall && fits(*size))
            .unwrap_or(tall.min(a.heading));
        let number = if state.has_value() {
            self.headline.0.as_str()
        } else {
            "\u{2013}"
        };
        line_label(c, title, number, tall, bold, state.ink(t), false);
        let detail = self.card.drawn(DETAIL);
        self.card
            .paint_detail(c, detail, &self.headline.1, low, p.muted, t);
        let (start, end) = (self.card.drawn(START), self.card.drawn(END));
        let ink = state.ink(t).with_opacity(shown);
        let quiet = p.muted.with_opacity(shown);
        match size {
            GlanceSize::Small => {}
            GlanceSize::Medium => {
                let medium = (a.meta, FontWeight::Medium);
                line_label(c, start, &self.from.1, medium.0, medium.1, ink, true);
                line_label(c, end, &self.to.1, medium.0, medium.1, ink, true);
                let words = self.card.content(t);
                let row = font::line_height(a.meta);
                for i in 0..2 {
                    let Some((name, value)) = self.facts.get(i) else {
                        break;
                    };
                    let y = words.bottom() - row * (2 - i) as f32 - s.s0_5 * (1 - i) as f32;
                    let at = Rect::new(words.x, y, title.width, row);
                    let regular = FontWeight::Regular;
                    line_label(c, at, name, a.meta, regular, quiet, false);
                    let used = font::measure_text(name, a.meta, regular).width + s.s1_5;
                    let at = Rect::new(at.x + used, y, (at.width - used).max(0.), row);
                    line_label(c, at, value, a.meta, FontWeight::SemiBold, ink, false);
                }
            }
            GlanceSize::Large => {
                let tall = font::line_height(a.heading);
                let first = |r: Rect| Rect::new(r.x, r.y, r.width, tall);
                let second = |r: Rect| Rect::new(r.x, r.y + tall, r.width, r.height - tall);
                line_label(c, first(start), &self.from.1, a.heading, bold, ink, false);
                right_label(c, first(end), &self.to.1, (a.heading, bold), ink);
                let regular = FontWeight::Regular;
                line_label(
                    c,
                    second(start),
                    &self.from.0,
                    a.copy,
                    regular,
                    quiet,
                    false,
                );
                right_label(c, second(end), &self.to.0, (a.copy, regular), quiet);
                let words = self.card.content(t);
                let row = font::line_height(a.meta);
                let y = words.bottom() - row - font::line_height(a.copy_lg);
                let rule = y - s.s3;
                c.fill_rect(
                    Rect::new(words.x, rule, words.width, t.border_width()),
                    p.border_subtle.with_opacity(0.6 * shown),
                );
                let count = self.facts.len().min(3);
                for (i, (name, value)) in self.facts.iter().take(3).enumerate() {
                    let wide = words.width / count as f32;
                    let x = words.x + wide * i as f32;
                    let at = Rect::new(x, y, wide - s.s2, row);
                    line_label(c, at, name, a.meta, regular, quiet, false);
                    let at = Rect::new(x, at.bottom(), at.width, font::line_height(a.copy_lg));
                    line_label(c, at, value, a.copy_lg, bold, ink, false);
                }
                if let Some((_, on)) = self.reminder.as_ref().filter(|_| !self.button.is_empty()) {
                    let strong = on.then(|| state.tint(glance_color(t, 0), t));
                    let button = (REMIND, self.button, IconName::Bell);
                    paint_round(c, &self.strip, button, strong, ctx);
                }
            }
        }
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.progress.is_moving()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            self.card.advance(*dt_ms, &ctx.theme.motion);
            self.progress.advance(*dt_ms, &ctx.theme.motion);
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
