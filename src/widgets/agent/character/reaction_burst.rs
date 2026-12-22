//! The short flourish when somebody reacts.
use super::{
    MAX_LINE, agent_name, held,
    ink::{Digest, Pen, chance, heart, leaf, lerp, oval, picture, pt, slab, star},
    reaction::{self, Reaction},
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, Event, EventResponse, LayoutNode,
    LivePoliteness, OverlapPolicy, Point, Rect, Semantics, Size, Theme, UiContext, Widget,
    WidgetId, WidgetRole,
    graphics::{GeometryCache, Transform2D},
    theme::Motion,
};
use std::f32::consts::{PI, TAU};

/// Length of one flourish.
const LIFE_MS: f32 = 900.;
/// Flourishes shown together. An older one gives way to a new one.
const MOST: usize = 6;
/// Pieces that fly off a mark.
const PIECES: usize = 9;

#[derive(Debug)]
struct Flight {
    reaction: Reaction,
    /// From the top left corner of the child, so it stays with a message that scrolls. Before
    /// the first layout, where the app said.
    from: Point,
    seed: u64,
    ms: f32,
    mark: GeometryCache,
    pieces: GeometryCache,
}

/// Wraps any widget and plays a short flourish over it when somebody reacts: the mark rises from
/// where it was put, and a few small shapes that belong to it fly off and vanish.
///
/// It lasts nine tenths of a second and follows from the seed alone, so the same seed always
/// looks the same. The child keeps every event; the flourish cannot be touched and never moves
/// the layout. It may leave the bounds of the child by up to 72 pixels, inside whatever clips the
/// child. With reduced motion the mark simply stands at its place for that time. Assistive
/// technology hears who reacted and how.
///
/// ```
/// use rusty_gui::{Point, Reaction, ReactionBurst, Text};
/// let mut message = ReactionBurst::new(Text::new("The release is out."));
/// message.burst(Reaction::Cheer, Point::new(120., 40.), 7);
/// message.burst_from("Ada", Reaction::Love, Point::new(150., 40.), 8);
/// ```
#[derive(Debug)]
pub struct ReactionBurst<W> {
    id: WidgetId,
    live: WidgetId,
    child: W,
    flights: Vec<Flight>,
    bounds: Rect,
    announced: String,
    reduced: bool,
    /// The place of the child is known.
    placed: bool,
}
impl<W: Widget> ReactionBurst<W> {
    /// Wraps `child`.
    #[must_use]
    pub fn new(child: W) -> Self {
        Self {
            id: WidgetId::next(),
            live: WidgetId::next(),
            child,
            flights: Vec::new(),
            bounds: Rect::ZERO,
            announced: String::new(),
            reduced: false,
            placed: false,
        }
    }
    /// The wrapped widget.
    #[must_use]
    pub fn child(&self) -> &W {
        &self.child
    }
    /// The wrapped widget.
    pub fn child_mut(&mut self) -> &mut W {
        &mut self.child
    }
    /// Plays `reaction` from `at`, in window coordinates. A position that is not finite starts
    /// at the middle of the child.
    pub fn burst(&mut self, reaction: Reaction, at: Point, seed: u64) {
        if self.flights.len() == MOST {
            self.flights.remove(0);
        }
        self.announced = reaction.label().to_owned();
        self.flights.push(Flight {
            reaction,
            from: if self.placed { self.local(at) } else { at },
            seed,
            ms: 0.,
            mark: GeometryCache::new(),
            pieces: GeometryCache::new(),
        });
    }
    /// Plays the reaction of somebody else, named for assistive technology.
    pub fn burst_from(&mut self, who: &str, reaction: Reaction, at: Point, seed: u64) {
        self.burst(reaction, at, seed);
        let who = held(who, MAX_LINE);
        self.announced = format!("{}: {}", agent_name(&who), reaction.label());
    }
    fn local(&self, at: Point) -> Point {
        if at.x.is_finite() && at.y.is_finite() {
            Point::new(at.x - self.bounds.x, at.y - self.bounds.y)
        } else {
            Point::new(self.bounds.width * 0.5, self.bounds.height * 0.5)
        }
    }
    /// Whether a flourish is still on screen.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        !self.flights.is_empty()
    }
    fn paint_flight(&self, c: &mut Canvas<'_>, f: &Flight, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let origin = Point::new(self.bounds.x + f.from.x, self.bounds.y + f.from.y);
        let now = f.ms / LIFE_MS;
        let side = s.s8 + s.s2;
        if self.reduced {
            let mark = Rect::new(origin.x - side * 0.5, origin.y - side * 0.5, side, side);
            reaction::paint(c, &f.mark, mark, f.reaction, 0., 1., ctx);
            return;
        }
        let reach = s.s8 * 4.5;
        let area = Rect::new(origin.x - reach * 0.5, origin.y - reach * 0.5, reach, reach);
        // Pieces leave quickly and settle; the last third is only their shrinking.
        let step = (now * 54.).floor();
        let mut digest = Digest::new(f.seed);
        digest.add(f.reaction as u64);
        digest.add(step as u64);
        digest.color(reaction::spark(t, f.reaction, 0));
        picture(c, &f.pieces, area, digest, ctx, |frame| {
            reaction::centered(frame, area, |pen| {
                pieces(pen, f.reaction, f.seed, step / 54., t);
            });
        });
        // The mark: grows once to its size, rises, and fades near the top.
        let grow = Motion::ease_enter((f.ms / 160.).min(1.));
        let size = (side * lerp(0.55, 1., grow)).round();
        let sway = (now * PI).sin() * lerp(-5., 5., chance(f.seed, 50));
        let y = origin.y - s.s8 * 1.45 * Motion::ease_enter(now);
        let mark = Rect::new(origin.x + sway - size * 0.5, y - size * 0.5, size, size);
        let fade = ((1. - now) / 0.28).clamp(0., 1.);
        reaction::paint(c, &f.mark, mark, f.reaction, 0., fade, ctx);
    }
}

/// Small shapes that belong to a reaction, `now` of the way through.
fn pieces(pen: &mut Pen<'_>, kind: Reaction, seed: u64, now: f32, t: &Theme) {
    let inks = kind.inks(t);
    for n in 0..PIECES {
        let luck = |k: u64| chance(seed, n as u64 * 8 + k);
        // Spread evenly around the circle, then nudged, so no seed leaves a hole.
        let turn = TAU * (n as f32 + 0.15 + 0.7 * luck(0)) / PIECES as f32;
        let start = 0.10 * luck(1);
        let life = ((now - start) / (0.90 - start)).clamp(0., 1.);
        if life <= 0. || life >= 1. {
            continue;
        }
        let out = Motion::ease_enter(life);
        let far = lerp(26., 43., luck(2)) * out;
        let (sin, cos) = turn.sin_cos();
        // Everything has a little weight and sinks at the end.
        let at = pt(sin * far, -cos * far + 9. * life * life);
        let shrink = (1. - ((life - 0.55) / 0.45).max(0.)).max(0.);
        let size = lerp(4.2, 6.8, luck(3)) * shrink * (life * 7.).min(1.);
        let color = reaction::spark(t, kind, n);
        let spin = Transform2D::rotate((luck(4) - 0.5) * 2.4 + life * (luck(5) - 0.5) * 3.)
            .then(Transform2D::translate(at.x, at.y));
        match kind {
            Reaction::Love => pen.fill(&heart(at, size * 1.7), color),
            Reaction::Done | Reaction::Wow | Reaction::Agree => {
                pen.fill(&star(at, size, size * 0.34, 4, 0.), color);
            }
            Reaction::Laugh | Reaction::Sad => {
                let tear = if n % 3 == 0 {
                    inks.accent_shade
                } else {
                    inks.accent
                };
                pen.fill(
                    &leaf(pt(at.x, at.y - size), PI, size * 1.9, size * 1.2),
                    tear,
                );
            }
            Reaction::Thanks => pen.with(spin, |pen| {
                pen.fill(&oval(0., 0., size * 0.62, size * 1.05), color);
            }),
            Reaction::Cheer => pen.with(spin, |pen| {
                if n % 3 == 2 {
                    pen.fill(&oval(0., 0., size * 0.6, size * 0.6), color);
                } else {
                    let w = size * 1.7;
                    pen.fill(&slab(-w * 0.5, -w * 0.25, w, w * 0.5, w * 0.12), color);
                }
            }),
            Reaction::Idea | Reaction::Looking => {
                pen.fill(&oval(at.x, at.y, size * 0.62, size * 0.62), color);
            }
        }
    }
}

impl<W: Widget> Widget for ReactionBurst<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        self.is_playing() || self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if !self.is_playing() {
            self.child.tick_interval_ms()
        } else if self.reduced && !self.child.wants_tick() {
            // Only the end of the picture is awaited.
            Some(100.)
        } else {
            None
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        if !std::mem::replace(&mut self.placed, true) {
            for n in 0..self.flights.len() {
                self.flights[n].from = self.local(self.flights[n].from);
            }
        }
        self.reduced = ctx.theme.motion.reduced;
        let child = self.child.layout(r, ctx);
        let said = Rect::new(r.x, r.y, r.width.min(1.), r.height.min(1.));
        let live = LayoutNode::new(self.live, "Reaction", WidgetRole::Text, said).with_semantics(
            Semantics::new(AccessRole::Status)
                .named("Reaction")
                .with_text_value(self.announced.clone())
                .live(LivePoliteness::Polite),
        );
        LayoutNode::new(self.id, "Reaction burst", WidgetRole::Container, r)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(vec![child, live])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
        for flight in &self.flights {
            self.paint_flight(c, flight, ctx);
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = self.child.handle_event(e, ctx);
        if let Event::Tick { dt_ms } = *e {
            if self.is_playing() {
                let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
                for f in &mut self.flights {
                    f.ms += dt;
                }
                let before = self.flights.len();
                self.flights.retain(|f| f.ms < LIFE_MS);
                if self.flights.is_empty() {
                    // So that the same reaction is news the next time.
                    self.announced.clear();
                    r.needs_repaint = true;
                }
                r.needs_repaint |= !ctx.theme.motion.reduced || before != self.flights.len();
            }
        }
        r.request_tick |= self.is_playing();
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.child.handle_accessibility_action(target, action, ctx)
    }
}
