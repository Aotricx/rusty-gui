//! What the cards with a picture that lives share: their pulse, the colors of things in this
//! light, and a field to draw them on.
use super::home_parts::{
    Act, BUTTON, Controls, Look, Story, Told, paper, shape, sign_disc, text, well,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{
    Animated, Canvas, Color, CornerRadii, Easing, FontWeight, IconName, Insets, Pace, Point, Rect,
    Theme, WidgetId, color::Oklch, font, prelude::UiContext, theme::ThemeMode,
    theme_presets::data_color, widgets::draw_icon,
};

/// The pulse of a card: how far its picture has come, and when the next one is due.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::widgets) struct Beat {
    pub shown: bool,
    /// Motion is welcome.
    pub lively: bool,
    pub waited: f32,
    /// Seconds of work that were drawn.
    pub clock: f32,
    /// The line a screen reader says when it changes.
    pub voice: Option<WidgetId>,
}

/// The [`Widget`](crate::Widget) of a card with `id`, `card`, `controls`, `beat` and `ease`.
///
/// It has `summary`, `arrange`, `paint_parts` and `act`. `aims` says where each value of `ease`
/// is on its way to, `runs` how many milliseconds a picture stands while it lives and `None` at
/// rest, and `pass` takes the seconds that went by. What `aloud` gives is said when it changes.
macro_rules! live_card {
    ($card:ty) => {
        impl $card {
            /// Whether something is on its way to its place.
            fn moves(&self) -> bool {
                let aims = self.aims();
                self.card.is_moving() || self.ease.iter().zip(aims).any(|(e, aim)| e.value() != aim)
            }
            /// The values to draw now.
            #[allow(dead_code)]
            fn now(&self) -> [f32; { <$card>::EASES }] {
                if self.beat.lively {
                    self.ease.map(|e| e.value())
                } else {
                    self.aims()
                }
            }
        }
        impl Widget for $card {
            fn id(&self) -> WidgetId {
                self.id
            }
            fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
                self.card.measure(c)
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                if !std::mem::replace(&mut self.beat.shown, true) {
                    let aims = self.aims();
                    for (value, aim) in self.ease.iter_mut().zip(aims) {
                        value.snap_to(aim);
                    }
                }
                self.beat.lively = !ctx.theme.motion.reduced;
                self.arrange(r, ctx);
                let p = &ctx.theme.palette;
                let words = self.card.state().words().unwrap_or_default().to_owned();
                let name = super::spoken([self.summary().as_str(), words.as_str()]);
                let mut children = self.controls.nodes();
                let news = self.aloud();
                if !news.is_empty() && self.card.state().is_live() {
                    let voice = *self.beat.voice.get_or_insert_with(WidgetId::next);
                    let news = super::spoken([news.as_str()]);
                    // Below everything that can be pressed.
                    let edge = GlanceCard::margin(ctx.theme);
                    let high = edge * 0.5;
                    let line = Rect::new(r.x + edge, r.bottom() - high, r.width - edge * 2., high);
                    let said = Semantics::new(AccessRole::Status)
                        .named(&news)
                        .live(crate::LivePoliteness::Polite);
                    let line = LayoutNode::new(voice, &news, WidgetRole::Text, line);
                    children.push(line.with_semantics(said));
                }
                LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
                    .with_semantics(Semantics::new(AccessRole::Group).named(&name))
                    .with_contrast(p.muted, p.surface, false)
                    .with_children(children)
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                self.card.paint_card(c, ctx.theme);
                c.push_clip(self.card.open_area(c.current_clip(), ctx.theme));
                self.paint_parts(c, ctx, self.seen(ctx.theme));
                c.pop_clip();
            }
            fn wants_tick(&self) -> bool {
                (self.beat.lively && self.moves()) || self.runs().is_some()
            }
            fn tick_interval_ms(&self) -> Option<f32> {
                if self.beat.lively && self.moves() {
                    return None;
                }
                self.runs()
            }
            fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
                let (mut response, act) = self.controls.event(self.id, e, ctx);
                if let Some(act) = act {
                    self.act(act);
                }
                self.beat.lively = !ctx.theme.motion.reduced;
                if let Event::Tick { dt_ms } = e {
                    response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
                    if let Some(frame) = self.runs() {
                        self.beat.waited += dt_ms.max(0.);
                        if self.beat.waited >= frame - 1. {
                            let gone = std::mem::take(&mut self.beat.waited) / 1000.;
                            self.pass(gone);
                            response.needs_repaint = true;
                        }
                    }
                }
                let aims = self.aims();
                for (value, aim) in self.ease.iter_mut().zip(aims) {
                    response = response.merge(tick(value, aim, e, ctx.theme));
                }
                response.request_tick |= self.wants_tick();
                response
            }
            card_access!();
        }
    };
}
pub(in crate::widgets) use live_card;

/// Values that glide to what the app says.
pub(in crate::widgets) fn eases<const N: usize>() -> [Animated<f32>; N] {
    std::array::from_fn(|_| Animated::new(0., Pace::Slow, Easing::EaseOutCubic))
}
/// A number of the app that can be drawn: `NaN` is 0.
pub(in crate::widgets) fn part(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0., 1.)
    } else {
        0.
    }
}

/// The colors of things in the light of the theme, gray when the reading is old.
#[derive(Clone, Copy)]
pub(in crate::widgets) struct Tones<'a> {
    pub t: &'a Theme,
    pub state: &'a GlanceState,
    pub dark: bool,
}
impl<'a> Tones<'a> {
    pub fn new(t: &'a Theme, card: &'a GlanceCard) -> Self {
        let dark = t.mode == ThemeMode::Dark;
        Self {
            t,
            state: card.state(),
            dark,
        }
    }
    /// The hue of a data color, as light as said on a pale card and on a dark one.
    pub fn of(&self, index: usize, [pale, dark]: [f32; 2], chroma: f32) -> Color {
        let hue = data_color(self.t, index).to_oklch().h;
        let light = if self.dark { dark } else { pale };
        let color = Oklch::new(light, chroma, hue).to_srgb_gamut();
        self.state.tint(Color::from_oklch(color), self.t)
    }
    /// White things.
    pub fn white(&self) -> Color {
        self.state.tint(paper(self.t), self.t)
    }
    /// The darkest neutral color of either mode.
    pub fn night(&self) -> Color {
        let step = if self.dark { 1 } else { 12 };
        self.t.palette.neutral_scale.step(step)
    }
    /// Metal from dark at 0 to its shine at 1.
    pub fn steel(&self, k: f32) -> Color {
        let (low, high) = if self.dark { (0.2, 0.62) } else { (0.5, 0.95) };
        self.of(0, [low + (high - low) * k; 2], 0.008)
    }
}

/// A field to draw on, `scale` pixels for each step, with its middle at `o`. `y` goes down.
pub(in crate::widgets) struct Field<'c, 'p> {
    pub c: &'c mut Canvas<'p>,
    pub o: Point,
    pub scale: f32,
}
impl<'c, 'p> Field<'c, 'p> {
    /// A field that is `high` steps high in `r`, from its top. The middle of `r` is at 0.
    pub fn new(c: &'c mut Canvas<'p>, r: Rect, high: f32) -> Self {
        let scale = r.height / high;
        let o = Point::new(r.center().x, r.y);
        Self { c, o, scale }
    }
    pub fn at(&self, x: f32, y: f32) -> Point {
        Point::new(self.o.x + x * self.scale, self.o.y + y * self.scale)
    }
    pub fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let at = self.at(x, y);
        Rect::new(at.x, at.y, w * self.scale, h * self.scale)
    }
    /// A path as in SVG.
    pub fn fill(&mut self, path: &str, color: Color) {
        for part in shape(path, |x, y| self.at(x, y), self.scale) {
            self.c.fill_polygon(&part, color);
        }
    }
    /// A path that is turned by `angle` and `size` large, with its zero at a point.
    pub fn stamp(&mut self, path: &str, (x, y): (f32, f32), [angle, size]: [f32; 2], color: Color) {
        let (sin, cos) = angle.sin_cos();
        let to = |px: f32, py: f32| {
            let (dx, dy) = (px * cos - py * sin, px * sin + py * cos);
            self.at(x + dx * size, y + dy * size)
        };
        for part in shape(path, to, self.scale * size) {
            self.c.fill_polygon(&part, color);
        }
    }
    pub fn poly(&mut self, points: &[(f32, f32)], color: Color) {
        let points: Vec<_> = points.iter().map(|p| self.at(p.0, p.1)).collect();
        self.c.fill_polygon(&points, color);
    }
    pub fn rect(&mut self, [x, y, w, h]: [f32; 4], round: f32, color: Color) {
        let r = self.area(x, y, w, h);
        let round = CornerRadii::all((round * self.scale).min(r.width.min(r.height) * 0.5));
        self.c.fill_rounded_rect(r, round, color);
    }
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: Color) {
        let (a, b) = (self.at(a.0, a.1), self.at(b.0, b.1));
        self.c.draw_line(a, b, (width * self.scale).max(0.6), color);
    }
    pub fn dot(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        let at = self.at(x, y);
        self.c
            .fill_circle(at, (radius * self.scale).max(0.4), color);
    }
    /// A band through `points` that goes from one width to another, in one piece.
    pub fn ribbon(&mut self, points: &[(f32, f32)], [from, to]: [f32; 2], color: Color) {
        if points.len() < 2 {
            return;
        }
        let last = points.len() - 1;
        let side = |i: usize, sign: f32| {
            let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = dx.hypot(dy).max(1e-4);
            let half = (from + (to - from) * i as f32 / last as f32) * 0.5 * sign;
            (
                points[i].0 - dy / long * half,
                points[i].1 + dx / long * half,
            )
        };
        let mut edge: Vec<_> = (0..=last).map(|i| side(i, 1.)).collect();
        edge.extend((0..=last).rev().map(|i| side(i, -1.)));
        self.poly(&edge, color);
    }
    /// Soft light around a point.
    pub fn light(&mut self, (x, y): (f32, f32), [w, h]: [f32; 2], color: Color, strength: f32) {
        let (o, clip) = (self.at(x, y), self.c.current_clip());
        let reach = Point::new(w * self.scale, h * self.scale);
        super::home_parts::light(self.c, clip, 0., o, reach, color, strength);
    }
}
/// A point on a curve with one handle.
pub(in crate::widgets) fn bend(a: (f32, f32), b: (f32, f32), c: (f32, f32), k: f32) -> (f32, f32) {
    let l = 1. - k;
    let mix = |a: f32, b: f32, c: f32| l * l * a + 2. * l * k * b + k * k * c;
    (mix(a.0, b.0, c.0), mix(a.1, b.1, c.1))
}
/// A line of air that moves: steam or smoke from a point upwards.
pub(in crate::widgets) fn steam(
    f: &mut Field<'_, '_>,
    from: (f32, f32),
    high: f32,
    clock: f32,
    color: Color,
) {
    const PARTS: usize = 18;
    let at = |k: f32| {
        let sway = (k * 5.2 - clock * 1.6 + from.0).sin() * 3.2 * k + (k * 2.3 - clock).sin() * k;
        (from.0 + sway, from.1 - high * k)
    };
    let strong = f32::from(color.a) / 255.;
    for i in 0..PARTS {
        let k = i as f32 / PARTS as f32;
        let show = (k * 5.).min(1.) * (1. - k).powf(1.4);
        let ink = color.with_alpha(strong * show);
        f.line(at(k), at(k + 1.2 / PARTS as f32), 1.1 + 1.8 * k, ink);
    }
}

/// The round button of a [`Story`].
pub(in crate::widgets) fn story_button(
    c: &mut Canvas<'_>,
    (card, controls, id): (&GlanceCard, &Controls, WidgetId),
    icon: IconName,
    tone: Option<Color>,
    ctx: &UiContext<'_>,
) {
    if !controls.has(BUTTON) {
        return;
    }
    let (t, can) = (ctx.theme, controls.enabled(BUTTON));
    let look = controls.look(id, BUTTON, ctx);
    let place = card.drawn(BUTTON);
    sign_disc(c, place, look, tone.filter(|_| can), can, t, |c, r, ink| {
        draw_icon(c, r, icon, t.input_border_width(), ink);
    });
}
/// Where a finger finds the round button of a [`Story`].
pub(in crate::widgets) fn button_room(story: &Story, ctx: &UiContext<'_>) -> Rect {
    let room = ((ctx.control_height() - story.button.height) * 0.5).max(0.);
    if story.button.is_empty() {
        story.button
    } else {
        story.button.inflate(room)
    }
}

/// The lines of a [`Story`] with news that must not be cut: words of a fault or a warning.
///
/// In Medium they take as many lines as they need. Where a button stands below, the name makes
/// room for the first of them.
pub(in crate::widgets) fn paint_news(
    c: &mut Canvas<'_>,
    card: &GlanceCard,
    story: &Story,
    (told, news): (&mut Told, &str),
    t: &Theme,
    seen: f32,
) {
    let place = story.more;
    if card.size() != GlanceSize::Medium || news.is_empty() || !card.state().has_value() {
        return story.paint(c, card, told, t, seen);
    }
    let (size, weight) = (t.type_scale.copy, FontWeight::Regular);
    let mut lines = vec![String::new()];
    for word in news.split_whitespace() {
        let Some(line) = lines.last_mut() else { break };
        let longer = format!("{line} {word}");
        let fits = font::measure_text(&longer, size, weight).width <= place.width;
        match () {
            () if line.is_empty() => line.push_str(word),
            () if fits => *line = longer,
            () => lines.push(word.into()),
        }
    }
    let mut lines = lines.into_iter().peekable();
    let mut first = lines.next().unwrap_or_default();
    if lines.peek().is_some() && !story.button.is_empty() {
        told.name = std::mem::replace(&mut first, lines.by_ref().collect::<Vec<_>>().join(" "));
    }
    told.more = first;
    story.paint(c, card, told, t, seen);
    let y = card.drawn(super::home_parts::DETAIL).bottom() + t.spacing.s0_5;
    let ink = t.palette.muted.with_alpha(seen);
    for (i, line) in lines.take(2).enumerate() {
        let y = y + place.height * (i + 1) as f32;
        let r = Rect::new(place.x, y, place.width, place.height);
        super::home_parts::text(c, t, r, &line, (size, weight), ink, 0.);
    }
}
/// Values as a hill in the bar of a [`Story`], with words before it and a mark on its peak.
pub(in crate::widgets) fn paint_hill(
    c: &mut Canvas<'_>,
    r: Rect,
    words: &str,
    (values, most): (&[f32], f32),
    tone: Color,
    t: &Theme,
    seen: f32,
) {
    if r.is_empty() || values.len() < 2 {
        return;
    }
    let (s, tone) = (t.spacing, tone.with_alpha(seen));
    c.push_clip(r);
    let round = CornerRadii::all(t.radii.control());
    c.fill_rounded_rect(r, round, well(t).with_alpha(seen));
    let font = (t.type_scale.meta, FontWeight::Regular);
    let place = Rect::new(r.x + s.s2, r.y, r.width, r.height);
    let muted = t.palette.muted.with_alpha(seen);
    text(c, t, place, words, font, muted, 0.);
    let from = place.x + font::measure_text(words, font.0, font.1).width + s.s3;
    let high = r.height - s.s2;
    let hill = Rect::new(from, r.y + s.s1_5, r.right() - from - s.s2, high);
    const PARTS: usize = 48;
    let last = (values.len() - 1) as f32;
    let value = |k: f32| {
        let at = k * last;
        let i = at as usize;
        let next = values.get(i + 1).unwrap_or(&values[i]);
        values[i] + (next - values[i]) * super::home_parts::smooth(at.fract())
    };
    let line: Vec<_> = (0..=PARTS)
        .map(|i| {
            let k = i as f32 / PARTS as f32;
            let up = part(value(k) / most.max(f32::EPSILON));
            Point::new(hill.x + hill.width * k, hill.bottom() - high * up)
        })
        .collect();
    let mut area = line.clone();
    area.extend([hill.right(), hill.x].map(|x| Point::new(x, r.bottom())));
    c.fill_polygon(&area, tone.with_alpha(0.25 * seen));
    crate::widgets::fields::draw_way(c, &line, s.s0_5, tone);
    if let Some(peak) = line.iter().min_by(|a, b| a.y.total_cmp(&b.y)) {
        c.fill_circle(*peak, s.s1, tone);
        c.fill_circle(*peak, s.s0_5, t.palette.surface.with_alpha(seen));
    }
    c.pop_clip();
}
/// The place of a small button with a word at the right of the title in Large.
pub(in crate::widgets) fn title_button(story: &Story, words: &str, t: &Theme) -> Rect {
    let title = story.place(super::home_parts::TITLE);
    let wide = super::home_parts::word_width(false, words, t);
    let high = t.control_heights.md;
    let y = title.y + (title.height - high) * 0.5;
    Rect::new(title.right() - wide, y, wide, high)
}

/// How high a row of [`choices`] is.
pub(in crate::widgets) fn choice_height(ctx: &UiContext<'_>) -> f32 {
    ctx.control_height()
}
/// How high up to eight choices are in a card of this width. Where they would be too narrow for a
/// finger they take two rows.
pub(in crate::widgets) fn choices_height(width: f32, count: usize, ctx: &UiContext<'_>) -> f32 {
    let (high, s) = (ctx.control_height(), ctx.theme.spacing);
    let room = Rect::new(0., 0., width - s.s8, high);
    if ctx.compact && choice_place(room, count, 0, ctx.theme).width < high {
        high * 2. + s.s2
    } else {
        high
    }
}
/// The place of each of `count` choices in `r`: beside each other, or in two rows where
/// [`choices_height`] made room for them.
pub(in crate::widgets) fn choice_place(r: Rect, count: usize, i: usize, t: &Theme) -> Rect {
    let touch = t.control_heights.touch;
    let two = count > 4 && r.height >= touch * 2.;
    let columns = if two { count.div_ceil(2) } else { count.max(1) };
    let gap = if two { t.spacing.s2 } else { t.spacing.s1_5 };
    let wide = (r.width - gap * (columns - 1) as f32) / columns as f32;
    let high = if two {
        (r.height - gap) * 0.5
    } else {
        r.height
    };
    let (column, row) = ((i % columns) as f32, (i / columns) as f32);
    Rect::new(
        r.x + (wide + gap) * column,
        r.y + (high + gap) * row,
        wide,
        high,
    )
}
/// Words beside each other of which one is chosen.
pub(in crate::widgets) fn choices<'a>(
    c: &mut Canvas<'_>,
    r: Rect,
    words: impl ExactSizeIterator<Item = (&'a str, bool, Look)>,
    (usable, seen): (bool, f32),
    t: &Theme,
) {
    let (p, a) = (&t.palette, t.type_scale);
    let count = words.len();
    for (i, (name, on, look)) in words.enumerate() {
        let place = choice_place(r, count, i, t);
        let round = CornerRadii::all(t.radii.control().min(place.height * 0.5));
        let fill = match (on, look) {
            (_, Look { press: true, .. }) => p.press,
            (true, _) => p.surface.mix(p.text, 0.12),
            (_, Look { hover: true, .. }) => p.hover,
            _ => well(t),
        };
        c.fill_rounded_rect(place, round, fill.with_alpha(seen));
        if on {
            let edge = p.text.with_alpha(0.55 * seen);
            c.stroke_rounded_rect(place, round, t.border_width(), edge);
        }
        if look.focus {
            c.draw_focus_ring(place, round, t.focus_width, t.focus_offset, p.focus);
        }
        let weight = if on {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        };
        let ink = if usable { p.text } else { p.muted };
        let inner = place.inset(Insets::symmetric(t.spacing.s1, 0.));
        text(
            c,
            t,
            inner,
            name,
            (a.copy, weight),
            ink.with_alpha(seen),
            0.5,
        );
    }
}
/// A sign in the middle of a picture that something is wrong.
pub(in crate::widgets) fn fault_mark(c: &mut Canvas<'_>, o: Point, side: f32, t: &Theme) {
    let r = Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side);
    let round = CornerRadii::all(side * 0.5);
    let color = data_color(t, 1);
    c.draw_elevation_shadow(r, round, 1, t.mode);
    c.fill_rounded_rect(r, round, color);
    let ink = super::home_parts::ink_on(color, t);
    let r = r.inset(Insets::all(side * 0.22));
    draw_icon(c, r, IconName::Warning, t.input_border_width(), ink);
}
/// Which control was pressed.
pub(in crate::widgets) fn pressed(act: Act) -> Option<usize> {
    match act {
        Act::Press(key) => Some(key),
        _ => None,
    }
}
/// Whether a card is small, so that its picture says less.
pub(in crate::widgets) fn is_small(card: &GlanceCard) -> bool {
    card.size() == GlanceSize::Small
}
