//! A brief finish for a goal that is reached.
use super::{
    MAX_LINE, MAX_SENTENCE,
    actor::Actor,
    agent_name, held,
    ink::{Digest, Inks, Pen, chance, leaf, lerp, oval, picture, polyline, pt, slab, star},
    one_line,
    pose::CompanionState,
};
use crate::{
    AccessAction, AccessRole, Button, Canvas, Constraints, Event, EventResponse, FontWeight,
    LayoutNode, LivePoliteness, Point, Rect, Router, Semantics, Size, Theme, UiContext, Widget,
    WidgetId, WidgetRole, data_color,
    graphics::{GeometryCache, Transform2D},
    input::RouteItem,
    paint::{TextAlign, WrappedText, measure_wrapped},
    theme::Motion,
    untrusted::display_text,
    widgets::ButtonVariant,
};
use std::f32::consts::{PI, TAU};

/// From the first piece to the last one at rest.
const LIFE_MS: f32 = 1_500.;
/// The character lands from its third hop.
const LANDED_MS: f32 = 1_560.;
/// Leaves on each side of the wreath.
const LEAVES: usize = 7;
/// Loose pieces of confetti.
const PIECES: usize = 26;

/// Marks a completed goal: a wreath closes leaf by leaf around a check mark or around the agent
/// that did the work, while confetti flies out and comes to rest as an even garland.
///
/// It plays once for about a second and a half, then stays as the picture it ended with and asks for
/// no more frames. With reduced motion that picture is there from the start, so nothing is lost.
/// The seed decides where each piece lands. A button is optional; [`Self::take_action`] reports
/// it.
///
/// ```
/// use rusty_gui::Celebration;
/// let done = Celebration::new("Release published")
///     .with_detail("214 checks passed on the first try.")
///     .with_agent("Juniper")
///     .with_action("See what changed");
/// ```
#[derive(Debug)]
pub struct Celebration {
    id: WidgetId,
    title: String,
    detail: String,
    actor: Option<(String, Actor)>,
    action: Option<Button>,
    acted: bool,
    seed: u64,
    ms: f32,
    motion: bool,
    router: Router<()>,
    rects: Rects,
    cache: GeometryCache,
}

#[derive(Debug, Clone, Copy, Default)]
struct Rects {
    emblem: Rect,
    title: Rect,
    detail: Rect,
    action: Rect,
    size: Size,
}

impl Celebration {
    /// Celebrates `title`, such as "Survey finished".
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        let title = held(title, MAX_SENTENCE);
        Self {
            id: WidgetId::next(),
            seed: super::ink::seed_of(&title),
            title,
            detail: String::new(),
            actor: None,
            action: None,
            acted: false,
            ms: 0.,
            motion: true,
            router: Router::new(),
            rects: Rects::default(),
            cache: GeometryCache::new(),
        }
    }
    /// Adds a sentence beneath the title.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = held(detail, MAX_SENTENCE);
        self
    }
    /// Puts the character of the agent `name` inside the wreath instead of the check mark.
    #[must_use]
    pub fn with_agent(mut self, name: impl Into<String>) -> Self {
        let name = held(name, MAX_LINE);
        let mut actor = Actor::new(&name);
        actor.begin(CompanionState::Happy);
        // The confetti says it already.
        actor.sparkles = false;
        if self.ms >= LANDED_MS {
            actor.finish();
        }
        self.actor = Some((name, actor));
        self
    }
    /// Adds one button. Without a word on it there is none.
    #[must_use]
    pub fn with_action(mut self, label: impl Into<String>) -> Self {
        let label = held(label, MAX_LINE);
        self.action = (!label.trim().is_empty())
            .then(|| Button::new(one_line(&label)).with_variant(ButtonVariant::Secondary));
        self
    }
    /// Chooses the arrangement of the confetti. By default it follows from the title.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }
    /// Starts at the finished picture, for a goal that was reached earlier.
    #[must_use]
    pub fn settled(mut self) -> Self {
        self.ms = LANDED_MS;
        if let Some((_, actor)) = &mut self.actor {
            actor.finish();
        }
        self
    }
    /// Plays once more.
    pub fn replay(&mut self) {
        self.ms = 0.;
        if let Some((_, actor)) = &mut self.actor {
            actor.begin(CompanionState::Happy);
        }
    }
    /// Whether the picture is complete.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        !self.motion || self.ms >= LIFE_MS
    }
    /// Whether the button was pressed since the last call.
    pub fn take_action(&mut self) -> bool {
        std::mem::take(&mut self.acted)
    }
    fn plan(&self, origin: Point, width: f32, ctx: &UiContext<'_>) -> Rects {
        let t = ctx.theme;
        let s = t.spacing;
        let width = if width.is_finite() { width } else { s.s8 * 12. };
        let text = width.min(s.s8 * 12.);
        let emblem = Size::new((s.s8 * 8.).min(width), (s.s8 * 5.5).min(width * 0.6875));
        let copy = if ctx.compact {
            t.type_scale.copy_lg
        } else {
            t.type_scale.copy
        };
        let title = measure_wrapped(
            &display_text(&self.title),
            t.type_scale.heading,
            FontWeight::SemiBold,
            text,
        );
        let mut y = origin.y + emblem.height + s.s2;
        let x = origin.x + (width - text) * 0.5;
        let mut out = Rects {
            emblem: Rect::new(
                origin.x + (width - emblem.width) * 0.5,
                origin.y,
                emblem.width,
                emblem.height,
            ),
            title: Rect::new(x, y, text, title.height.ceil()),
            ..Rects::default()
        };
        y = out.title.bottom();
        if !self.detail.is_empty() {
            let size =
                measure_wrapped(&display_text(&self.detail), copy, FontWeight::Regular, text);
            out.detail = Rect::new(x, y + s.s1, text, size.height.ceil());
            y = out.detail.bottom();
        }
        if let Some(button) = &self.action {
            let size = button.measure(Constraints::loose(Size::new(text, f32::INFINITY)), ctx);
            let h = size.height.max(ctx.control_height());
            out.action = Rect::new(
                origin.x + (width - size.width) * 0.5,
                y + s.s4,
                size.width,
                h,
            );
            y = out.action.bottom();
        }
        out.size = Size::new(emblem.width.max(text), y - origin.y);
        out
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focus = self
            .router
            .focused()
            .and_then(|()| self.action.as_ref().map(Widget::id));
        self.router.paint_ctx(self.id, focus, ctx)
    }
    /// The square in the middle of the wreath.
    fn center(&self) -> Rect {
        let e = self.rects.emblem;
        let side = e.height * 0.62;
        Rect::new(
            e.center().x - side * 0.5,
            e.y + e.height * 0.5 - side * 0.5,
            side,
            side,
        )
    }
}

/// One moment of the wreath and the confetti, in a box 160 wide and 110 tall around the origin.
fn garland(pen: &mut Pen<'_>, seed: u64, now: f32, medal: bool, t: &Theme) {
    let dark = Inks::new(t, 5, 3);
    let gold = Inks::new(t, 3, 5);
    // Confetti: out from the middle, then down a little to its place on two even rings.
    for n in 0..PIECES {
        let luck = |k: u64| chance(seed, 1_000 + n as u64 * 8 + k);
        let start = 0.16 * luck(0);
        let life = ((now - start) / (0.94 - start)).clamp(0., 1.);
        if life <= 0. {
            continue;
        }
        let out = Motion::ease_enter(life);
        let turn = TAU * (n as f32 + 0.5 + 0.6 * (luck(1) - 0.5)) / PIECES as f32;
        let ring = if n % 2 == 0 { 1. } else { 0.80 };
        let (sin, cos) = turn.sin_cos();
        let rest = pt(sin * 74. * ring, -cos * 49. * ring);
        // The path bows upward and lands exactly on its resting place.
        let at = pt(
            rest.x * out,
            rest.y * out - 13. * (life * PI).sin() * (1. - life),
        );
        let spin = lerp(5., 0., out) * (luck(2) - 0.5) + (luck(3) - 0.5) * 2.6;
        let size = lerp(3.4, 5., luck(4)) * (life * 6.).min(1.);
        let color = data_color(t, [0, 3, 4, 2, 6, 1][n % 6]);
        pen.with(
            Transform2D::rotate(spin).then(Transform2D::translate(at.x, at.y)),
            |pen| match n % 4 {
                0 | 2 => pen.fill(
                    &slab(-size * 0.8, -size * 0.36, size * 1.6, size * 0.72, 0.7),
                    color,
                ),
                1 => pen.fill(&oval(0., 0., size * 0.48, size * 0.48), color),
                _ => pen.fill(&star(pt(0., 0.), size * 0.95, size * 0.34, 4, 0.), color),
            },
        );
    }
    // The wreath closes from the foot of the ring upwards, both sides together.
    let radius = 38.;
    let sprout = ((now - 0.10) / 0.62).clamp(0., 1.);
    for side in [-1., 1.] {
        let sweep = 2.42 * Motion::ease_enter(sprout);
        if sweep > 0.02 {
            let points: Vec<(f32, f32)> = (0..=24)
                .map(|k| {
                    let a = PI - side * (0.10 + sweep * k as f32 / 24.);
                    (a.sin() * radius, -a.cos() * radius)
                })
                .collect();
            pen.stroke(
                &polyline(&points),
                1.7,
                dark.accent_shade.mix(dark.shade, 0.7),
            );
        }
        for n in 0..LEAVES {
            let along = (n as f32 + 0.6) / LEAVES as f32;
            let open = ((sprout - along * 0.72) / 0.28).clamp(0., 1.);
            if open <= 0. {
                continue;
            }
            let open = Motion::ease_enter(open);
            let a = PI - side * (0.10 + 2.42 * along);
            let root = pt(a.sin() * radius, -a.cos() * radius);
            // Leaves lie along the ring, one outward and one inward of the stem.
            let ahead = a - side * PI * 0.5;
            for (away, tint) in [(0.62, dark.body), (-0.56, dark.shade)] {
                let long = lerp(15.5, 11., along) * open;
                pen.shape(
                    &leaf(root, ahead + side * away, long, long * 0.52),
                    tint,
                    dark.line,
                );
            }
        }
    }
    // A bow where the two sides meet.
    let tie = (now / 0.22).min(1.);
    for side in [-1., 1.] {
        pen.shape(
            &leaf(pt(0., radius), side * 1.95, 11. * tie, 8. * tie),
            gold.body,
            gold.line,
        );
    }
    pen.shape(&oval(0., radius, 3. * tie, 3. * tie), gold.shade, gold.line);
    if medal {
        let grow = Motion::ease_enter(((now - 0.12) / 0.3).clamp(0., 1.));
        if grow > 0. {
            let r = 19.5 * grow;
            pen.shape(&oval(0., 0., r, r), gold.shade, gold.line);
            pen.fill(
                &oval(-0.7 * grow, -0.9 * grow, r * 0.88, r * 0.88),
                gold.body,
            );
            // The check is written, not switched on.
            let ink = ((now - 0.38) / 0.3).clamp(0., 1.);
            let (a, b, c) = ((-8.2, 0.8), (-2.3, 6.8), (9.2, -6.6));
            let bend = 0.34;
            if ink > 0. {
                let first = (ink / bend).min(1.);
                let mut points = vec![a, (lerp(a.0, b.0, first), lerp(a.1, b.1, first))];
                if ink > bend {
                    let rest = (ink - bend) / (1. - bend);
                    points.push((lerp(b.0, c.0, rest), lerp(b.1, c.1, rest)));
                }
                pen.stroke(&polyline(&points), 4.4, gold.face);
            }
        }
    }
}

impl Widget for Celebration {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        let picture = if self.actor.is_some() {
            LANDED_MS
        } else {
            LIFE_MS
        };
        self.motion && (self.ms < picture || self.actor.as_ref().is_some_and(|a| a.1.is_active()))
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(self.plan(Point::ZERO, c.max_width, ctx).size)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        self.motion = !t.motion.reduced;
        if let Some((_, actor)) = &mut self.actor {
            actor.sync(&t.motion);
        }
        self.rects = self.plan(Point::new(r.x, r.y), r.width, ctx);
        let fc = self.child(ctx);
        let said = if self.detail.is_empty() {
            self.title.clone()
        } else {
            format!("{}. {}", self.title, self.detail)
        };
        let words = Rect::new(
            self.rects.title.x,
            self.rects.title.y,
            self.rects.title.width,
            self.rects
                .title
                .height
                .max(self.rects.detail.bottom() - self.rects.title.y),
        );
        let mut nodes = vec![
            LayoutNode::new(
                WidgetId::derived(self.id, 0),
                "Goal",
                WidgetRole::Text,
                words,
            )
            .with_contrast(p.text, p.surface, false)
            .with_semantics(
                Semantics::new(AccessRole::Status)
                    .named("Goal reached")
                    .with_text_value(display_text(&said).into_owned())
                    .live(LivePoliteness::Polite),
            ),
        ];
        if let Some(button) = &mut self.action {
            nodes.push(button.layout(self.rects.action, &fc));
        }
        let name = self.actor.as_ref().map_or_else(
            || "Celebration".to_owned(),
            |a| format!("{} celebrates", agent_name(&a.0)),
        );
        LayoutNode::new(self.id, "Goal reached", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(name))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let area = self.rects.emblem;
        let now = if self.is_settled() {
            1.
        } else {
            (self.ms / LIFE_MS * 90.).floor() / 90.
        };
        let mut digest = Digest::new(self.seed);
        digest.add((now * 90.).round() as u64);
        digest.add(u64::from(self.actor.is_some()));
        digest.color(data_color(t, 0));
        digest.color(p.surface);
        picture(c, &self.cache, area, digest, ctx, |frame| {
            let unit = area.width / 160.;
            let stage = Transform2D::scale(unit, unit)
                .then(Transform2D::translate(area.width * 0.5, area.height * 0.5));
            frame.with_transform(stage, |frame| {
                let mut pen = Pen {
                    frame,
                    weight: (0.9 / unit).clamp(0.7, 1.4),
                };
                garland(&mut pen, self.seed, now, self.actor.is_none(), t);
            });
        });
        if let Some((_, actor)) = &self.actor {
            actor.paint(c, self.center(), ctx);
        }
        let copy = if ctx.compact {
            t.type_scale.copy_lg
        } else {
            t.type_scale.copy
        };
        let write = |c: &mut Canvas<'_>, text: &str, r: Rect, size, weight, ink| {
            if !r.is_empty() {
                let style = WrappedText::new(size, weight, ink).with_align(TextAlign::Center);
                c.draw_text_wrapped(&display_text(text), r, &style);
            }
        };
        write(
            c,
            &self.title,
            self.rects.title,
            t.type_scale.heading,
            FontWeight::SemiBold,
            p.text,
        );
        write(
            c,
            &self.detail,
            self.rects.detail,
            copy,
            FontWeight::Regular,
            p.muted,
        );
        if let Some(button) = &self.action {
            button.paint(c, &self.child(ctx));
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = EventResponse::IGNORED;
        if let Some(button) = &mut self.action {
            let mut items = [RouteItem::leaf((), self.rects.action, button)];
            r = self.router.route(self.id, &mut items, e, ctx);
        }
        if let Event::Tick { dt_ms } = *e {
            let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
            r.needs_repaint |= !self.is_settled();
            if self.ms < LANDED_MS {
                self.ms = (self.ms + dt).min(LANDED_MS);
            }
            if let Some((_, actor)) = &mut self.actor {
                if self.ms >= LANDED_MS {
                    actor.rest();
                }
                r.needs_repaint |= actor.advance(dt, &ctx.theme.motion);
            }
        }
        if let Some(button) = &mut self.action {
            self.acted |= button.was_clicked();
        }
        r.request_tick |= self.wants_tick();
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let fc = self.child(ctx);
        let Some(button) = &mut self.action else {
            return EventResponse::IGNORED;
        };
        let r = button.handle_accessibility_action(target, action, &fc);
        if r.request_focus {
            self.router.set_focused(Some(()));
        }
        self.acted |= button.was_clicked();
        r
    }
}
