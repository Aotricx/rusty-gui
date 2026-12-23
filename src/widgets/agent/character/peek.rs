//! A character that looks over the edge of another widget.
use super::{
    MAX_LINE,
    actor::{Actor, is_inside_window},
    agent_name,
    figure::{self, Species},
    held,
    ink::{Digest, picture},
    pose::{CompanionState, FRAME_MS},
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, Event, EventResponse, LayoutNode,
    LivePoliteness, MouseButton, OverlapPolicy, Point, Rect, Semantics, Size, UiContext, Widget,
    WidgetId, WidgetRole,
    animation::{Animated, Easing, Pace},
    graphics::GeometryCache,
    theme::Motion,
};

/// Part of the figure above the edge, from the top of its box down to the chin.
const SHOWN: f32 = 0.75;
/// How long a character stays down after somebody pressed it.
const HIDE_MS: f32 = 900.;

/// Puts an agent's character behind the upper edge of any widget, most often a composer.
///
/// It holds on to the edge and watches: the caret while somebody types, otherwise the pointer.
/// [`Self::set_state`] makes it think, talk or wait like any
/// [`Companion`](super::Companion). [`Self::set_eyes_covered`] is for passwords and other
/// secrets: both hands go over the eyes until the field is done. [`Self::set_ducked`] sends it
/// out of sight without moving the widget below, and pressing it makes it duck for a moment.
///
/// The character is company, not a control: it takes no tab stop, and every event reaches the
/// widget below first. Room for its head is always reserved, so nothing jumps.
///
/// ```
/// use rusty_gui::{CompanionPeek, CompanionState, TextBox};
/// let mut field = CompanionPeek::new("Juniper", TextBox::new().with_placeholder("Message Juniper"))
///     .with_position(0.9);
/// field.set_state(CompanionState::Thinking);
/// field.set_eyes_covered(true);
/// ```
#[derive(Debug)]
pub struct CompanionPeek<W> {
    id: WidgetId,
    figure_id: WidgetId,
    child: W,
    name: String,
    actor: Actor,
    position: f32,
    ducked: bool,
    covered: bool,
    /// Time until a character that was pressed comes back.
    hiding: f32,
    up: Animated<f32>,
    cover: Animated<f32>,
    target: Option<Point>,
    pointer: Option<Point>,
    figure: Rect,
    edge: f32,
    paws: GeometryCache,
    forearms: GeometryCache,
}
impl<W> CompanionPeek<W> {
    /// The character of agent `name` behind `child`.
    #[must_use]
    pub fn new(name: impl Into<String>, child: W) -> Self {
        let name = held(name, MAX_LINE);
        let mut actor = Actor::new(&name);
        actor.arms = false;
        Self {
            id: WidgetId::next(),
            figure_id: WidgetId::next(),
            child,
            actor,
            name,
            position: 0.88,
            ducked: false,
            covered: false,
            hiding: 0.,
            up: Animated::new(1., Pace::Slow, Easing::EaseOutCubic),
            cover: Animated::new(0., Pace::Normal, Easing::EaseOutCubic),
            target: None,
            pointer: None,
            figure: Rect::ZERO,
            edge: 0.,
            paws: GeometryCache::new(),
            forearms: GeometryCache::new(),
        }
    }
    /// Chooses the species instead of the one that follows from the name.
    #[must_use]
    pub fn with_species(mut self, species: Species) -> Self {
        self.actor.species = species;
        self
    }
    /// Starts in `state` without a transition.
    #[must_use]
    pub fn with_state(mut self, state: CompanionState) -> Self {
        self.actor.begin(state);
        self
    }
    /// Place along the edge, from `0.0` at the start to `1.0` at the end.
    #[must_use]
    pub fn with_position(mut self, position: f32) -> Self {
        self.position = if position.is_nan() {
            0.5
        } else {
            position.clamp(0., 1.)
        };
        self
    }
    /// Starts out of sight.
    #[must_use]
    pub fn with_ducked(mut self, ducked: bool) -> Self {
        self.ducked = ducked;
        self.up.snap_to(if ducked { 0. } else { 1. });
        self
    }
    /// Starts with the eyes covered.
    #[must_use]
    pub fn with_eyes_covered(mut self, covered: bool) -> Self {
        self.covered = covered;
        self.cover.snap_to(if covered { 1. } else { 0. });
        self
    }
    /// The widget below.
    #[must_use]
    pub fn child(&self) -> &W {
        &self.child
    }
    /// The widget below.
    pub fn child_mut(&mut self) -> &mut W {
        &mut self.child
    }
    /// Changes what the character does.
    pub fn set_state(&mut self, state: CompanionState) {
        self.actor.set_state(state);
    }
    /// What the character does.
    #[must_use]
    pub fn state(&self) -> CompanionState {
        self.actor.state()
    }
    /// Hides the character behind the edge, or lets it come up again.
    pub fn set_ducked(&mut self, ducked: bool) {
        self.ducked = ducked;
    }
    /// Whether it hides, on its own account or the app's.
    #[must_use]
    pub fn is_ducked(&self) -> bool {
        self.ducked || self.hiding > 0.
    }
    /// Covers the eyes, for a field with a secret.
    pub fn set_eyes_covered(&mut self, covered: bool) {
        self.covered = covered;
    }
    /// Whether the eyes are covered.
    #[must_use]
    pub fn are_eyes_covered(&self) -> bool {
        self.covered
    }
    /// Looks at a point in window coordinates, ahead of caret and pointer.
    pub fn look_at(&mut self, target: Option<Point>) {
        self.target = target;
    }

    fn status(&self) -> &str {
        if self.is_ducked() {
            "Out of sight"
        } else if self.covered {
            "Not looking"
        } else {
            let state = self.actor.state();
            self.actor.words(state, state.label()).1
        }
    }
    fn side(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 2.
    }
    fn band(ctx: &UiContext<'_>) -> f32 {
        (Self::side(ctx) * SHOWN).round() + ctx.theme.spacing.s1
    }
    fn aim(&mut self, motion: &Motion) {
        self.up
            .set_target(if self.is_ducked() { 0. } else { 1. }, motion);
        self.cover
            .set_target(if self.covered { 1. } else { 0. }, motion);
    }
    fn is_playing(&self) -> bool {
        self.hiding > 0. || self.up.active() || self.cover.active() || self.is_visible_and_alive()
    }
    /// A character out of sight needs no frames of its own.
    fn is_visible_and_alive(&self) -> bool {
        self.up.value() > 0. && self.actor.is_active()
    }
    /// Where the figure stands now, with the part below the edge still to be cut off.
    fn standing(&self) -> Rect {
        let down = (1. - self.up.value()) * (self.edge - self.figure.y);
        Rect::new(
            self.figure.x,
            self.figure.y + down,
            self.figure.width,
            self.figure.height,
        )
    }
}
impl<W: Widget> CompanionPeek<W> {
    fn watch(&mut self, ctx: &UiContext<'_>) {
        let motion = &ctx.theme.motion;
        self.aim(motion);
        let caret = ctx
            .focused
            .and_then(|_| self.child.ime_cursor_rect(ctx))
            .map(|r| r.center());
        let target = if self.covered {
            None
        } else if motion.reduced {
            self.target
        } else {
            self.target.or(caret).or(self.pointer)
        };
        self.actor.look(self.figure, target, motion);
    }
}
impl<W: Widget> Widget for CompanionPeek<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        self.is_playing() || self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let own = self.is_playing().then(|| {
            let quick = self.up.active() || self.cover.active() || self.actor.is_blending();
            if quick { 0. } else { FRAME_MS }
        });
        let child = self
            .child
            .wants_tick()
            .then(|| self.child.tick_interval_ms().unwrap_or(0.));
        // The faster of the two; zero stands for every display frame.
        let pace = match (own, child) {
            (Some(a), Some(b)) => a.min(b),
            (a, b) => a.or(b)?,
        };
        (pace > 0.).then_some(pace)
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let band = Self::band(ctx);
        let size = self.child.measure(
            Constraints {
                min_height: (c.min_height - band).max(0.),
                max_height: (c.max_height - band).max(0.),
                ..c
            },
            ctx,
        );
        c.constrain(Size::new(size.width, size.height + band))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let band = Self::band(ctx).min(r.height);
        self.edge = r.y + band;
        // Hands stay clear of rounded corners.
        let margin = t.radii.lg.min(r.width * 0.25);
        let side = Self::side(ctx).min(band / SHOWN).min(r.width).floor();
        let room = (r.width - side - 2. * margin).max(0.);
        self.figure = Rect::new(
            r.x + (r.width - side - room) * 0.5 + room * self.position,
            self.edge - side * (SHOWN + self.actor.species.peek_rise() / figure::BOX),
            side,
            side,
        );
        let child = self.child.layout(
            Rect::new(r.x, self.edge, r.width, (r.height - band).max(0.)),
            ctx,
        );
        self.actor.sync(&t.motion);
        let state = self.actor.state();
        self.actor.say(state, state.label());
        self.watch(ctx);
        let shown = Rect::new(self.figure.x, r.y, side, band);
        let figure = LayoutNode::new(
            self.figure_id,
            agent_name(&self.name).into_owned(),
            WidgetRole::Surface,
            shown,
        )
        .with_semantics(
            Semantics::new(AccessRole::Image)
                .named(agent_name(&self.name).into_owned())
                .with_text_value(self.status())
                .with_role_description("agent character")
                .live(LivePoliteness::Polite),
        );
        LayoutNode::new(self.id, "Field with a companion", WidgetRole::Container, r)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(vec![figure, child])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
        let up = self.up.value();
        if up <= 0. {
            return;
        }
        let at = self.standing();
        c.push_clip(Rect::new(
            self.figure.x,
            self.figure.y,
            self.figure.width,
            self.edge - self.figure.y,
        ));
        self.actor.paint(c, at, ctx);
        let cover = self.cover.value();
        let inks = self.actor.inks(ctx.theme);
        let mut digest = Digest::new(self.actor.species as u64);
        digest.inks(&inks);
        digest.add((up * 256.) as u64);
        digest.add((cover * 256.) as u64);
        let edge = (SHOWN - 1.) * figure::BOX + figure::FLOOR + self.actor.species.peek_rise();
        let size = self.figure.size();
        if cover > 0. {
            picture(
                c,
                &self.forearms,
                self.figure,
                Digest(digest.0),
                ctx,
                |frame| {
                    figure::staged(frame, size, |pen| {
                        figure::forearms(pen, self.actor.species, &inks, edge, cover);
                    });
                },
            );
        }
        c.pop_clip();
        // The hands lie on the edge, whatever the rest does.
        picture(c, &self.paws, self.figure, digest, ctx, |frame| {
            figure::staged(frame, size, |pen| {
                figure::paws(pen, self.actor.species, &inks, edge, up, cover);
            });
        });
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let motion = &ctx.theme.motion;
        let mut r = self.child.handle_event(e, ctx);
        self.actor.sync(motion);
        match *e {
            Event::Tick { dt_ms } => {
                let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
                self.hiding = (self.hiding - dt).max(0.);
                self.watch(ctx);
                r.needs_repaint |= self.up.active() || self.cover.active();
                self.up.advance(dt, motion);
                self.cover.advance(dt, motion);
                if self.up.value() > 0. {
                    r.needs_repaint |= self.actor.advance(dt, motion);
                }
            }
            Event::PointerMove(p) => {
                self.pointer = is_inside_window(p).then_some(p);
                if self.up.value() > 0. {
                    self.actor.stir();
                }
                self.watch(ctx);
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if !r.handled
                && !self.is_ducked()
                && pos.y < self.edge
                && self.figure.contains_half_open(pos) =>
            {
                self.hiding = HIDE_MS;
                self.watch(ctx);
                r = r.merge(EventResponse::HANDLED_REPAINT);
            }
            Event::KeyDown { .. } | Event::TextInput { .. } => {
                self.actor.stir();
                self.watch(ctx);
            }
            _ => {}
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
