use super::{Act, Controls, Deed, draw_lines, line_label, lines_height, part_access, wrap};
use crate::{
    AccessAction, AccessRole, QrCode, Semantics,
    animation::{Easing, Pace},
    font,
    graphics::Transform2D,
    platform::{Haptic, haptic, portable::drawing::TurnLayer},
    prelude::*,
    widgets::glance::home_parts::of_hue,
};

/// What can be done with a [`TearTicket`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TicketState {
    /// The stub can be torn off.
    #[default]
    Ready,
    /// The stub is gone. The words say when, such as "Used at 7:42 PM".
    Used(String),
    /// It can no longer be used. The words say why.
    Over(String),
}

/// The words of a [`TearTicket`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketWords {
    /// The button for the keyboard and a screen reader.
    pub tear: String,
    /// The word stamped on a ticket after it was torn.
    pub used: String,
    /// The word stamped on a ticket that can no longer be used.
    pub over: String,
}
impl Default for TicketWords {
    fn default() -> Self {
        Self {
            tear: "Tear off the stub".into(),
            used: "Used".into(),
            over: "Over".into(),
        }
    }
}

const STUB: usize = 0;
/// The part that has to be torn before the rest comes off by itself.
const COMES_OFF: f32 = 0.86;

/// A ticket on paper. Whoever checks it pulls at the stub: it tears hole by hole along its
/// perforation, tilts, and comes off. Let go too early and nothing happened.
///
/// It lies on its side where there is room and stands on a phone. With the keyboard, Enter tears it
/// and Escape stops that while it is under way.
pub struct TearTicket {
    id: WidgetId,
    title: String,
    text: String,
    facts: Vec<(String, String)>,
    stub: String,
    code: Option<QrCode>,
    hue: Option<f32>,
    state: TicketState,
    words: TicketWords,
    /// How far it is torn, from 0 to 1, and which end it began at.
    torn: Animated<f32>,
    from_end: bool,
    drag: Option<(Point, Point)>,
    /// The keyboard tears it all the way.
    by_itself: bool,
    /// How far the stub fell after it came off, from 0 to 1. `None` while it is on.
    fall: Option<Animated<f32>>,
    was_torn: bool,
    controls: Controls,
    main: Rect,
    end: Rect,
    upright: bool,
    stub_layer: TurnLayer,
    stamp_layer: TurnLayer,
}
impl std::fmt::Debug for TearTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TearTicket")
            .field("title", &self.title)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}
impl TearTicket {
    /// A ticket with what it is for.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            title: title.into(),
            text: String::new(),
            facts: Vec::new(),
            stub: String::new(),
            code: None,
            hue: None,
            state: TicketState::Ready,
            words: TicketWords::default(),
            torn: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            from_end: false,
            drag: None,
            by_itself: false,
            fall: None,
            was_torn: false,
            controls: Controls::default(),
            main: Rect::ZERO,
            end: Rect::ZERO,
            upright: false,
            stub_layer: TurnLayer::default(),
            stamp_layer: TurnLayer::default(),
        }
    }
    /// Where it is or who it is from, below the title.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// Something with a name, such as "Row" and "7". Four of them fit well.
    #[must_use]
    pub fn with_fact(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.facts.push((name.into(), value.into()));
        self
    }
    /// The words on the stub, such as "Admit one".
    #[must_use]
    pub fn with_stub(mut self, words: impl Into<String>) -> Self {
        self.stub_layer.clear();
        self.stub = words.into();
        self
    }
    /// A code on the stub for the reader at the door. One that is too long is left out.
    #[must_use]
    pub fn with_code(mut self, code: &str) -> Self {
        self.stub_layer.clear();
        self.code = QrCode::new(code).ok();
        self
    }
    /// The color of its paper by hue, from 0 to 360. Without it, the accent of the theme.
    #[must_use]
    pub fn with_hue(mut self, hue: f32) -> Self {
        self.stub_layer.clear();
        self.hue = hue.is_finite().then_some(hue.rem_euclid(360.));
        self
    }
    /// What can be done with it at the beginning.
    #[must_use]
    pub fn with_state(mut self, state: TicketState) -> Self {
        self.set_state(state);
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: TicketWords) -> Self {
        self.stamp_layer.clear();
        self.words = words;
        self
    }
    /// What can be done with it.
    #[must_use]
    pub fn state(&self) -> &TicketState {
        &self.state
    }
    /// Says what can be done with it now. A stub that just came off goes on falling.
    pub fn set_state(&mut self, state: TicketState) {
        if state == TicketState::Ready {
            self.fall = None;
        }
        self.stamp_layer.clear();
        self.stub_layer.clear();
        self.state = state;
        self.torn.snap_to(0.);
        (self.drag, self.by_itself) = (None, false);
    }
    /// Whether the stub was torn off since the last call. Tell the service at the door, and set
    /// [`TicketState::Used`] with the time.
    pub fn take_torn(&mut self) -> bool {
        std::mem::take(&mut self.was_torn)
    }
    fn is_ready(&self) -> bool {
        self.state == TicketState::Ready
    }
    /// How far the tear goes, and the way across it.
    fn seam(&self) -> (Point, Point) {
        let r = self.main;
        if self.upright {
            (
                Point::new(r.x, r.bottom()),
                Point::new(r.right(), r.bottom()),
            )
        } else {
            (
                Point::new(r.right(), r.y),
                Point::new(r.right(), r.bottom()),
            )
        }
    }
    fn long(&self) -> f32 {
        if self.upright {
            self.main.width
        } else {
            self.main.height
        }
    }
    fn come_off(&mut self) {
        self.torn.snap_to(1.);
        (self.drag, self.by_itself) = (None, false);
        self.was_torn = true;
        self.fall = Some(Animated::new(0., Pace::Slow, Easing::EaseOutCubic));
        self.state = TicketState::Used(String::new());
        haptic(Haptic::Success);
    }
    fn tear_to(&mut self, k: f32) {
        // Every hole that gives way can be felt.
        let holes = (self.long() / HOLE).max(1.);
        let before = (self.torn.value() * holes) as i32;
        self.torn.snap_to(k.clamp(0., 1.));
        if (self.torn.value() * holes) as i32 > before {
            haptic(Haptic::Selection);
        }
        if k >= COMES_OFF {
            self.come_off();
        }
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        if !self.is_ready() {
            return;
        }
        match act {
            Act::Drag(_, pos) => {
                let (from, _) = *self.drag.get_or_insert((pos, pos));
                let by = Point::new(pos.x - from.x, pos.y - from.y);
                // Along the holes and away from the ticket both tear it.
                let (along, away) = if self.upright {
                    (by.x, by.y)
                } else {
                    (by.y, by.x)
                };
                if self.torn.value() < 0.02 {
                    self.from_end = along < 0.;
                }
                let along = if self.from_end { -along } else { along };
                let far = along.max(0.) + away.max(0.) * 0.8;
                self.drag = Some((from, pos));
                self.tear_to((far - 4.).max(0.) / self.long().max(1.) * 1.05);
            }
            Act::Drop(_) => {
                if self
                    .drag
                    .take()
                    .is_some_and(|(a, b)| (b.x - a.x).hypot(b.y - a.y) < 4.)
                {
                    // Only pressed: it lifts a corner to show what to do.
                    self.from_end = false;
                    self.torn.snap_to(0.12);
                }
            }
            Act::Undo(_) => (self.drag, self.by_itself) = (None, false),
            Act::Press(_) => {
                self.from_end = false;
                self.by_itself = true;
            }
            _ => {}
        }
    }
    fn paper(&self, t: &Theme) -> (Color, Color, Color) {
        let p = &t.palette;
        let tone = match self.hue {
            Some(hue) => of_hue(t, hue, 0.9, 0.05),
            None => p.accent_scale.step(3),
        };
        let paper = match t.mode {
            ThemeMode::Light => tone,
            ThemeMode::Dark => p.surface_overlay.mix(tone, 0.24),
        };
        let dead = !matches!(self.state, TicketState::Ready) && self.fall.is_none();
        let paper = if dead {
            paper.mix(p.surface_sunken, 0.6)
        } else {
            paper
        };
        let ink = super::ink_on(paper, t);
        (paper, ink, ink.mix(paper, if dead { 0.4 } else { 0.32 }))
    }
}
/// How far apart the holes of the perforation are.
const HOLE: f32 = 9.;

/// The outline of a piece of paper with round corners, and holes cut in half along one side.
struct Outline {
    r: Rect,
    round: f32,
    /// The side with the holes: 0 right, 1 bottom, 2 left, 3 top.
    side: usize,
}
impl Outline {
    fn points(&self) -> Vec<Point> {
        let r = self.r;
        let corners = [
            Point::new(r.right(), r.y),
            Point::new(r.right(), r.bottom()),
            Point::new(r.x, r.bottom()),
            Point::new(r.x, r.y),
        ];
        let notch = self.round * 0.75;
        let mut out = Vec::new();
        for side in 0..4 {
            // From this corner to the next one, clockwise.
            let (a, b) = (corners[side], corners[(side + 1) % 4]);
            let long = (b.x - a.x).hypot(b.y - a.y).max(1.);
            let along = Point::new((b.x - a.x) / long, (b.y - a.y) / long);
            let inside = Point::new(-along.y, along.x);
            let at = |far: f32, deep: f32| {
                Point::new(
                    a.x + along.x * far + inside.x * deep,
                    a.y + along.y * far + inside.y * deep,
                )
            };
            if side == self.side {
                // A larger bite at both ends, and small ones between them.
                let bite = |out: &mut Vec<Point>, o: f32, r: f32, from: f32, to: f32| {
                    for i in 0..=8 {
                        let w = from + (to - from) * i as f32 / 8.;
                        out.push(at(o - w.cos() * r, w.sin() * r));
                    }
                };
                let half = std::f32::consts::FRAC_PI_2;
                bite(&mut out, 0., notch, half, half * 2.);
                let count = ((long - notch * 2.) / HOLE).floor().max(1.);
                let step = (long - notch * 2.) / count;
                for n in 0..count as usize {
                    let o = notch + (n as f32 + 0.5) * step;
                    bite(&mut out, o, HOLE * 0.24, 0., half * 2.);
                }
                bite(&mut out, long, notch, 0., half);
            } else {
                // The corner at the end of this side, unless the bites begin there.
                if (side + 3) % 4 != self.side {
                    round_corner(&mut out, &at, self.round);
                }
            }
        }
        out
    }
}
/// The corner where a side begins.
fn round_corner(out: &mut Vec<Point>, at: &dyn Fn(f32, f32) -> Point, r: f32) {
    for i in 0..=8 {
        let w = std::f32::consts::FRAC_PI_2 * i as f32 / 8.;
        out.push(at(r - r * w.cos(), r - r * w.sin()));
    }
}
impl Widget for TearTicket {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        if c.max_width < s.s8 * 15. {
            let wide = c.max_width.min(s.s8 * 11.5);
            let main = self.main_height(wide, t);
            // A ticket from yesterday keeps no room for its stub.
            let old = matches!(self.state, TicketState::Used(_)) && self.fall.is_none();
            let stub = if old {
                s.s4 + font::line_height(t.type_scale.copy)
            } else {
                self.stub_side(t)
            };
            return c.constrain(Size::new(wide, main + stub + s.s2));
        }
        let wide = c.max_width.min(s.s8 * 20.);
        let main = self.main_height(wide - self.stub_side(t), t);
        c.constrain(Size::new(wide, main.max(self.stub_side(t)) + s.s2))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let upright = r.width < s.s8 * 15.;
        if upright != self.upright {
            self.stub_layer.clear();
        }
        self.upright = upright;
        if t.motion.reduced {
            if self.drag.is_none() && !self.by_itself {
                self.torn.snap_to(0.);
            }
            if let Some(fall) = &mut self.fall {
                fall.snap_to(1.);
            }
        }
        // The shadow needs a little room below.
        let r = Rect {
            height: (r.height - s.s2).max(1.),
            ..r
        };
        let stub = self.stub_side(t);
        let over = r.height - self.main_height(r.width, t);
        let stub = if self.upright { stub.min(over) } else { stub };
        if self.upright {
            self.main = Rect {
                height: (r.height - stub).max(1.),
                ..r
            };
            self.end = Rect::new(
                r.x,
                self.main.bottom(),
                r.width,
                r.bottom() - self.main.bottom(),
            );
        } else {
            self.main = Rect {
                width: (r.width - stub).max(1.),
                ..r
            };
            self.end = Rect::new(
                self.main.right(),
                r.y,
                r.right() - self.main.right(),
                r.height,
            );
        }
        self.controls.start();
        if self.is_ready() {
            self.controls
                .add(STUB, self.end, self.words.tear.clone(), Deed::Pull, true);
        }
        let mut name = vec![self.title.clone(), self.text.clone()];
        name.extend(self.facts.iter().map(|(a, b)| format!("{a} {b}")));
        match &self.state {
            TicketState::Ready => {}
            TicketState::Used(when) => name.extend([self.words.used.clone(), when.clone()]),
            TicketState::Over(why) => name.extend([self.words.over.clone(), why.clone()]),
        }
        name.retain(|n| !n.is_empty());
        let name = name.join(", ");
        let (paper, ink, _) = self.paper(t);
        let main = LayoutNode::new(self.id, &name, WidgetRole::Text, self.main)
            .with_contrast(ink, paper, false)
            .with_semantics(Semantics::new(AccessRole::StaticText).named(&name));
        let mut children = vec![main];
        let grip = self.end;
        children.extend(self.controls.nodes().into_iter().map(|n| n.with_grip(grip)));
        LayoutNode::new(self.id, "TearTicket", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&self.title))
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let (paper, _, _) = self.paper(t);
        let look = self.controls.look(self.id, STUB, ctx);
        let edge = if self.upright { 1 } else { 0 };
        let round = t.radii.xl;
        let piece = |c: &mut Canvas<'_>, r: Rect, side: usize| {
            let shape = Outline { r, round, side }.points();
            // A soft shadow that follows the outline.
            for i in 1..=4 {
                let y = i as f32 * 0.9;
                let low: Vec<_> = shape.iter().map(|p| Point::new(p.x, p.y + y)).collect();
                c.fill_polygon(&low, p.neutral_scale.step(12).with_alpha(0.035));
            }
            c.fill_polygon(&shape, paper);
        };
        let whole = matches!(self.state, TicketState::Ready | TicketState::Over(_));
        let rest = self.end;
        piece(c, self.main, edge);
        self.paint_main(c, t);
        if whole || self.fall.is_some() {
            let k = if self.fall.is_some() {
                1.
            } else {
                self.torn.value()
            };
            let fall = self.fall.as_ref().map(Animated::value);
            if k == 0. && fall.is_none() {
                piece(c, rest, edge + 2);
                self.paint_stub(c, t);
            } else {
                let fall = fall.unwrap_or(0.);
                if fall < 1. {
                    // It hangs at the last hole that still holds, and turns around it.
                    let (a, b) = self.seam();
                    let far = if self.from_end { 1. - k } else { k };
                    let o = Point::new(a.x + (b.x - a.x) * far, a.y + (b.y - a.y) * far);
                    let mut turn = 0.05 + 0.2 * k;
                    if self.from_end == self.upright {
                        // Away from the ticket, whichever end is loose.
                        turn = -turn;
                    }
                    if self.upright {
                        turn = -turn;
                    }
                    let turn = turn * (k * 6.).min(1.) * (1. + fall * 1.6);
                    let drop = fall * fall * s.s8 * 3.;
                    let side = fall * s.s6;
                    let (dx, dy) = if self.upright {
                        (0., drop)
                    } else {
                        (side, drop)
                    };
                    let way =
                        Transform2D::rotate_about(turn, o).then(Transform2D::translate(dx, dy));
                    let room = rest.inflate(s.s2);
                    self.stub_layer.paint(c, room, way, 1. - fall, t, |c| {
                        piece(c, rest, edge + 2);
                        self.paint_stub(c, t);
                    });
                }
            }
        }
        match &self.state {
            TicketState::Ready => {}
            TicketState::Used(when) => {
                let seen = self.fall.as_ref().map_or(1., Animated::value);
                self.paint_stamp(c, &self.words.used, seen, p.success, t);
                self.paint_when(c, when, seen, t);
            }
            TicketState::Over(_) => self.paint_stamp(c, &self.words.over, 1., p.danger, t),
        }
        if look.focus {
            let at = self.end.inset(Insets::all(s.s1));
            super::ring(c, at, CornerRadii::all(t.radii.lg), look, t);
        }
    }
    fn wants_tick(&self) -> bool {
        self.by_itself
            || self.drag.is_none() && self.torn.value() > 0. && self.fall.is_none()
            || self.fall.as_ref().is_some_and(|f| f.value() < 1.)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            let motion = &ctx.theme.motion;
            let was = self.wants_tick();
            if let Some(fall) = &mut self.fall {
                fall.set_target(1., motion);
                fall.advance(dt_ms * 0.45, motion);
            } else if self.by_itself {
                // Slow enough to stop it.
                let step = if motion.reduced { 1. } else { dt_ms / 900. };
                self.tear_to(self.torn.value() + step);
            } else if self.drag.is_none() {
                self.torn.set_target(0., motion);
                self.torn.advance(dt_ms, motion);
            }
            return EventResponse {
                needs_repaint: was,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        // Enter tears it slowly enough for Escape to stop it. A key that repeats changes nothing.
        if let (true, Event::KeyDown { key, .. }) = (ctx.is_focused(self.id), e) {
            let starts = self.is_ready() && matches!(key, Key::Enter | Key::Character(' '));
            let stops = self.by_itself && *key == Key::Escape;
            if starts || stops {
                if starts && !self.by_itself {
                    self.controls.set_focus(Some(STUB));
                    self.act(Act::Press(STUB), ctx);
                }
                self.by_itself &= !stops;
                return EventResponse {
                    request_tick: self.wants_tick(),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response.request_tick |= self.wants_tick();
        response
    }
    part_access!();
}
impl TearTicket {
    fn stub_side(&self, t: &Theme) -> f32 {
        t.spacing.s8 * 5.25
    }
    fn fact_rows(&self) -> usize {
        self.facts.len().div_ceil(2)
    }
    fn title_lines(&self, wide: f32, t: &Theme) -> crate::text::TextLayout {
        wrap(
            &self.title,
            (t.type_scale.heading, FontWeight::SemiBold),
            wide,
        )
    }
    fn main_height(&self, wide: f32, t: &Theme) -> f32 {
        let s = t.spacing;
        let title = self.title_lines(wide - s.s5 * 2., t);
        let mut high = s.s5 * 2. + lines_height(&title, 2);
        if !self.text.is_empty() {
            high += font::line_height(t.type_scale.copy);
        }
        let row = font::line_height(t.type_scale.label) + font::line_height(t.type_scale.copy_lg);
        let rows = self.fact_rows() as f32;
        high + if rows > 0. {
            s.s5 + rows * row + (rows - 1.) * s.s3
        } else {
            0.
        }
    }
    fn paint_main(&self, c: &mut Canvas<'_>, t: &Theme) {
        let s = t.spacing;
        let (_, ink, quiet) = self.paper(t);
        let r = self.main.inset(Insets::all(s.s5));
        let title = self.title_lines(r.width, t);
        draw_lines(c, &title, r, 2, ink);
        let mut y = r.y + lines_height(&title, 2);
        if !self.text.is_empty() {
            let size = t.type_scale.copy;
            let at = Rect::new(r.x, y, r.width, font::line_height(size));
            line_label(c, at, &self.text, size, FontWeight::Regular, quiet, false);
            y = at.bottom();
        }
        let (small, large) = (t.type_scale.label, t.type_scale.copy_lg);
        let row = font::line_height(small) + font::line_height(large);
        // They stand at the foot of the ticket when it is higher than they need.
        let rows = self.fact_rows() as f32;
        let high = rows * row + (rows - 1.) * s.s3;
        let y = (y + s.s5).max(r.bottom() - high);
        let half = r.width * 0.5;
        for (i, (name, value)) in self.facts.iter().enumerate() {
            let x = r.x + (i % 2) as f32 * half;
            let y = y + (i / 2) as f32 * (row + s.s3);
            let at = Rect::new(x, y, half - s.s2, font::line_height(small));
            line_label(c, at, name, small, FontWeight::Regular, quiet, false);
            let at = Rect::new(x, at.bottom(), half - s.s2, font::line_height(large));
            line_label(c, at, value, large, FontWeight::SemiBold, ink, false);
        }
    }
    fn paint_stub(&self, c: &mut Canvas<'_>, t: &Theme) {
        let s = t.spacing;
        let (_, ink, _) = self.paper(t);
        let r = self.end.inset(Insets::all(s.s4));
        let size = t.type_scale.copy;
        // A ticket that is over says why, and its code is too pale to be read at the door.
        let (stub, seen) = match &self.state {
            TicketState::Over(why) if !why.is_empty() => (why, 0.2),
            TicketState::Over(_) => (&self.stub, 0.2),
            _ => (&self.stub, 1.),
        };
        let said = wrap(stub, (size, FontWeight::SemiBold), r.width);
        let words = if stub.is_empty() {
            0.
        } else {
            lines_height(&said, 2) + s.s2
        };
        let side = r.width.min(r.height - words).max(1.);
        let y = r.y + (r.height - side - words) * 0.5;
        if let Some(code) = &self.code {
            let at = Rect::new(r.center().x - side * 0.5, y, side, side);
            // Readers need dark on light in every theme.
            let ground = super::paper(t);
            c.fill_rounded_rect(at, CornerRadii::all(t.radii.md), ground);
            let dark = super::ink_on(ground, t).with_alpha(seen);
            let n = code.size();
            let quiet = 2.;
            let unit = side / (n as f32 + quiet * 2.);
            for row in 0..n {
                let mut from = None;
                for column in 0..=n {
                    let on = column < n && code.module(column, row);
                    match (on, from) {
                        (true, None) => from = Some(column),
                        (false, Some(start)) => {
                            let x = at.x + (start as f32 + quiet) * unit;
                            let y = at.y + (row as f32 + quiet) * unit;
                            let wide = (column - start) as f32 * unit;
                            c.fill_rect(Rect::new(x, y, wide, unit + 0.1), dark);
                            from = None;
                        }
                        _ => {}
                    }
                }
            }
        }
        if !stub.is_empty() {
            let high = lines_height(&said, 2);
            let y = if self.code.is_some() {
                y + side + s.s2
            } else {
                r.center().y - high * 0.5
            };
            // Each line in the middle of the stub.
            let line = font::line_height(size);
            for (i, own) in said.lines.iter().take(2).enumerate() {
                let x = r.center().x - own.bounds.width * 0.5 - own.bounds.x;
                let y = y + i as f32 * line;
                c.draw_text_line(&said, i, Point::new(x, y), ink);
            }
        }
    }
    fn paint_stamp(&self, c: &mut Canvas<'_>, words: &str, seen: f32, ink: Color, t: &Theme) {
        let s = t.spacing;
        if seen <= 0.35 || words.is_empty() {
            return;
        }
        // It comes down from above the paper.
        let k = ((seen - 0.35) / 0.65).min(1.);
        let size = t.type_scale.heading;
        let wide = font::measure_text(words, size, FontWeight::SemiBold).width + s.s4 * 2.;
        let high = font::line_height(size) + s.s2;
        let r = self.main;
        let at = Rect::new(
            r.right() - wide - s.s6,
            r.y + (r.height - high) * 0.42,
            wide,
            high,
        );
        let o = at.center();
        let grow = 1. + (1. - k) * 0.5;
        let way = Transform2D::translate(-o.x, -o.y)
            .then(Transform2D::scale(grow, grow))
            .then(Transform2D::rotate_about(-0.16, Point::ZERO))
            .then(Transform2D::translate(o.x, o.y));
        self.stamp_layer
            .paint(c, at.inflate(s.s2), way, k * 0.9, t, |c| {
                let round = CornerRadii::all(t.radii.md);
                c.stroke_rounded_rect(at, round, t.focus_width * 1.5, ink);
                line_label(c, at, words, size, FontWeight::SemiBold, ink, true);
            });
    }
    /// Where the stub was, or below the stamp: when or why.
    fn paint_when(&self, c: &mut Canvas<'_>, words: &str, seen: f32, t: &Theme) {
        if words.is_empty() {
            return;
        }
        let s = t.spacing;
        let r = self.end.inset(Insets::all(s.s4));
        let size = t.type_scale.copy;
        let words = wrap(words, (size, FontWeight::Medium), r.width);
        let high = lines_height(&words, 3);
        let y = if self.upright {
            r.y
        } else {
            r.center().y - high * 0.5
        };
        let ink = t.palette.muted.with_alpha(seen);
        draw_lines(c, &words, Rect::new(r.x, y, r.width, high), 3, ink);
    }
}
