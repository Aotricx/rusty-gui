//! A little character that shows what an agent is doing.
use super::{
    MAX_LINE,
    actor::{Actor, is_inside_window},
    agent_name,
    figure::Species,
    held, one_line,
    pose::{CompanionState, FRAME_MS},
};
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, Key,
    LayoutNode, LivePoliteness, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext,
    Widget, WidgetId, WidgetRole, font, input::CursorIcon, widgets::line_label,
};

/// Edge length of the character's box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompanionSize {
    /// 32 logical pixels, beside a line of text.
    Xs,
    /// 48 logical pixels.
    Sm,
    /// 96 logical pixels.
    #[default]
    Md,
    /// 160 logical pixels.
    Lg,
}
impl CompanionSize {
    pub(crate) fn side(self, t: &Theme) -> f32 {
        t.spacing.s8
            * match self {
                Self::Xs => 1.,
                Self::Sm => 1.5,
                Self::Md => 3.,
                Self::Lg => 5.,
            }
    }
}

/// An original character that acts out what an agent is doing.
///
/// Name, species and colors follow from the agent's name, like
/// [`AgentAvatar`](crate::AgentAvatar), so the same agent always has the same face. Its eyes
/// follow the pointer over it, or any point given to [`Self::look_at`]. A press, Enter or Space
/// pets it; the app learns of that through [`Self::take_petted`].
///
/// Every state has its own posture and its own sign beside the character, and the caption names
/// it, so nothing depends on movement or color. States that last (listening, thinking, working,
/// talking) keep moving, gently and at thirty frames a second. The others settle after twelve
/// seconds and ask for no more frames. With reduced motion each state is one still picture.
///
/// ```
/// use rusty_gui::{Companion, CompanionState};
/// let mut juniper = Companion::new("Juniper").with_state(CompanionState::Thinking);
/// // Later, when the agent reports back:
/// juniper.set_state(CompanionState::Happy);
/// juniper.set_status(Some("Tests pass"));
/// ```
#[derive(Debug)]
pub struct Companion {
    id: WidgetId,
    name: String,
    status: Option<String>,
    actor: Actor,
    size: CompanionSize,
    caption: bool,
    interactive: bool,
    follow: bool,
    target: Option<Point>,
    /// The pointer, while it is near enough to be looked at.
    pointer: Option<Point>,
    /// The character with its caption: what can be touched, however wide the place is.
    bounds: Rect,
    figure: Rect,
    petted: bool,
}
impl Companion {
    /// An idle character for the agent `name`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        let name = held(name, MAX_LINE);
        Self {
            id: WidgetId::next(),
            actor: Actor::new(&name),
            name,
            status: None,
            size: CompanionSize::Md,
            caption: true,
            interactive: true,
            follow: true,
            target: None,
            pointer: None,
            bounds: Rect::ZERO,
            figure: Rect::ZERO,
            petted: false,
        }
    }
    /// Chooses the species instead of deriving it from the name.
    #[must_use]
    pub fn with_species(mut self, species: Species) -> Self {
        self.actor.species = species;
        self
    }
    /// Chooses the size.
    #[must_use]
    pub fn with_size(mut self, size: CompanionSize) -> Self {
        self.size = size;
        self
    }
    /// Sets the initial state, without a transition.
    #[must_use]
    pub fn with_state(mut self, state: CompanionState) -> Self {
        self.actor.begin(state);
        self
    }
    /// Shows or hides the words beneath the character. Without them, show the state nearby.
    #[must_use]
    pub fn with_caption(mut self, caption: bool) -> Self {
        self.caption = caption;
        self
    }
    /// Whether the character can be petted. When off it is a picture, outside the tab order.
    #[must_use]
    pub fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }
    /// Whether the eyes follow the pointer while it moves over the widget. On by default.
    #[must_use]
    pub fn with_follow_pointer(mut self, follow: bool) -> Self {
        self.follow = follow;
        self
    }
    /// Changes the state, blending from the present pose. The caption and the value read out
    /// follow when the new pose is complete, at once with reduced motion. Before the character
    /// was first laid out it takes the state without a blend.
    pub fn set_state(&mut self, state: CompanionState) {
        self.actor.set_state(state);
    }
    /// Takes a state without a blend, before anything was on screen.
    pub(crate) fn begin(&mut self, state: CompanionState) {
        self.actor.begin(state);
    }
    /// Current state.
    #[must_use]
    pub fn state(&self) -> CompanionState {
        self.actor.state()
    }
    /// Species on show.
    #[must_use]
    pub fn species(&self) -> Species {
        self.actor.species
    }
    /// Agent name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Replaces the words of the state with your own, such as "Reading the survey".
    pub fn set_status(&mut self, status: Option<impl Into<String>>) {
        self.status = status.map(|s| held(s, MAX_LINE));
    }
    /// Words for the present state, shown beneath the character and read out as its value once
    /// its pose is complete.
    #[must_use]
    pub fn status(&self) -> &str {
        self.status
            .as_deref()
            .unwrap_or_else(|| self.actor.state().label())
    }
    /// Looks at a point in window coordinates, such as the caret of a composer. `None` lets the
    /// eyes follow the pointer again.
    pub fn look_at(&mut self, target: Option<Point>) {
        self.target = target;
    }
    /// Level of the voice being heard or spoken, `0.0..=1.0`. `None` lets the character talk at
    /// its own rhythm.
    pub fn set_level(&mut self, level: Option<f32>) {
        self.actor.set_level(level);
    }
    /// Whether somebody petted the character since the last call.
    pub fn take_petted(&mut self) -> bool {
        std::mem::take(&mut self.petted)
    }
    pub(crate) fn is_interactive(&self) -> bool {
        self.interactive
    }
    /// Box of the character itself, without the caption.
    #[must_use]
    pub fn figure_bounds(&self) -> Rect {
        self.figure
    }
    fn caption_height(&self, t: &Theme) -> f32 {
        if self.caption {
            t.spacing.s1 + font::line_height(t.type_scale.label)
        } else {
            0.
        }
    }
    fn caption_width(&self, t: &Theme) -> f32 {
        if !self.caption {
            return 0.;
        }
        let (_, words) = self.shown();
        let words = one_line(words);
        font::measure_text(&words, t.type_scale.label, FontWeight::Medium)
            .width
            .ceil()
    }
    /// The state and words on screen, which wait for the pose they describe.
    fn shown(&self) -> (CompanionState, &str) {
        self.actor.words(self.actor.state(), self.status())
    }
    fn respond(&self, mut r: EventResponse) -> EventResponse {
        // The host replaces the pending frame on every event, so ask again each time.
        r.request_tick |= self.actor.is_active();
        r
    }
    fn react(&mut self) {
        self.actor.press();
        self.petted = true;
    }
}
impl Widget for Companion {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.actor.is_active()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (self.actor.is_active() && !self.actor.is_blending()).then_some(FRAME_MS)
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let mut side = self.size.side(t);
        if self.interactive && ctx.compact {
            side = side.max(t.control_heights.touch);
        }
        c.constrain(Size::new(
            side.max(self.caption_width(t)),
            side + self.caption_height(t),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        self.actor.sync(&t.motion);
        let status = self.status.as_deref();
        let state = self.actor.state();
        self.actor
            .say(state, status.unwrap_or_else(|| state.label()));
        let side = self
            .size
            .side(t)
            .min(r.width)
            .min((r.height - self.caption_height(t)).max(0.));
        let box_height = (r.height - self.caption_height(t)).max(0.);
        self.figure = Rect::new(
            r.center().x - side * 0.5,
            r.y + (box_height - side) * 0.5,
            side,
            side,
        );
        let least = if ctx.compact {
            t.control_heights.touch
        } else {
            t.control_heights.xs
        };
        let wide = side.max(self.caption_width(t)).max(least).min(r.width);
        self.bounds = Rect::new(r.center().x - wide * 0.5, r.y, wide, r.height);
        if t.motion.reduced {
            self.pointer = None;
        }
        self.actor
            .look(self.figure, self.target.or(self.pointer), &t.motion);
        let (state, words) = self.shown();
        let mut s = Semantics::new(if self.interactive {
            AccessRole::Button
        } else {
            AccessRole::Image
        })
        .named(agent_name(&self.name).into_owned())
        .with_text_value(one_line(words).into_owned())
        .with_role_description("agent character");
        if self.interactive {
            s = s.described("Press to pet");
        }
        if matches!(
            state,
            CompanionState::Waiting
                | CompanionState::Sorry
                | CompanionState::Confused
                | CompanionState::Happy
        ) {
            s = s.live(LivePoliteness::Polite);
        }
        LayoutNode::new(
            self.id,
            agent_name(&self.name).into_owned(),
            if self.interactive {
                WidgetRole::Control
            } else {
                WidgetRole::Surface
            },
            self.bounds,
        )
        .with_contrast(self.actor.inks(t).mark, t.palette.surface, true)
        .with_semantics(s)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.actor.paint(c, self.figure, ctx);
        if self.caption {
            let h = font::line_height(t.type_scale.label);
            let r = Rect::new(
                self.bounds.x,
                self.figure.bottom() + t.spacing.s1,
                self.bounds.width,
                h,
            );
            line_label(
                c,
                r,
                &one_line(self.shown().1),
                t.type_scale.label,
                FontWeight::Medium,
                t.palette.muted,
                true,
            );
        }
        if self.interactive && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(
                self.bounds,
                CornerRadii::all(t.radii.lg),
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let motion = &ctx.theme.motion;
        self.actor.sync(motion);
        let mut r = EventResponse::IGNORED;
        match *e {
            Event::Tick { dt_ms } => {
                r.needs_repaint = self.actor.advance(dt_ms, motion);
            }
            Event::PointerMove(p) => {
                let over = self.bounds.contains_half_open(p);
                if self.interactive && over {
                    r.cursor = Some(CursorIcon::Pointer);
                }
                // Following the pointer is movement too, so it stops with the rest.
                if self.follow && !motion.reduced {
                    let d = self.figure.center();
                    let near = is_inside_window(p)
                        && (p.x - d.x).hypot(p.y - d.y) < self.figure.width * 6.;
                    self.pointer = near.then_some(p);
                    self.actor
                        .look(self.figure, self.target.or(self.pointer), motion);
                    if over {
                        self.actor.stir();
                    }
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.interactive && self.bounds.contains_half_open(pos) => {
                self.react();
                r = EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.actor.is_held() => {
                self.actor.release();
                r = EventResponse::HANDLED_REPAINT;
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if self.interactive && ctx.is_focused(self.id) => {
                self.react();
                self.actor.release();
                r = EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                self.actor.release();
                r.needs_repaint = true;
            }
            _ => {}
        }
        self.respond(r)
    }
}
