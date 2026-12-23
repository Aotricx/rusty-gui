//! Several characters side by side, passing work to each other.
use super::{
    MAX_LINE,
    actor::Actor,
    agent_name,
    companion::CompanionSize,
    figure::Species,
    held,
    ink::{Digest, Inks, picture, pt, slab},
    one_line,
    pose::{CompanionState, FRAME_MS},
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Key, LayoutNode, LivePoliteness, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId,
    WidgetRole, font,
    graphics::GeometryCache,
    theme::Motion,
    widget::keyboard_action,
    widgets::{
        agent::chat_kit::{Targets, part_action, text_in},
        line_label,
    },
};
use std::{collections::VecDeque, f32::consts::PI};

/// Flight of a hand-off.
const FLIGHT_MS: f32 = 720.;
/// How long the receiver shows that something arrived.
const PLEASED_MS: f32 = 1_700.;
/// How long the line about the last hand-off stays when nothing moves.
const NOTE_MS: f32 = 4_000.;
/// How often its end is looked for while nothing else happens.
const NOTE_CHECK_MS: f32 = 250.;
/// Hand-offs waiting for their turn. Further ones arrive at once, without a flight.
const MOST_WAITING: usize = 8;

/// One agent of a [`CompanionCrew`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrewMember {
    /// Stable identifier used by events and hand-offs.
    pub id: String,
    /// Shown name. It also decides species and colors.
    pub name: String,
    /// What the agent is doing.
    pub state: CompanionState,
    /// Words in place of the state, such as "Reading the survey".
    pub status: Option<String>,
    /// Species instead of the one that follows from the name.
    pub species: Option<Species>,
}
impl CrewMember {
    /// An idle agent. Of a name, status or gift longer than 400 bytes the crew shows the start.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            state: CompanionState::Idle,
            status: None,
            species: None,
        }
    }
    /// Sets the state.
    #[must_use]
    pub fn with_state(mut self, state: CompanionState) -> Self {
        self.state = state;
        self
    }
    /// Sets the words beneath the name.
    #[must_use]
    pub fn with_status(mut self, status: impl Into<String>) -> Self {
        self.status = Some(status.into());
        self
    }
    /// Chooses the species.
    #[must_use]
    pub fn with_species(mut self, species: Species) -> Self {
        self.species = Some(species);
        self
    }
    fn words(&self) -> &str {
        self.status.as_deref().unwrap_or_else(|| self.state.label())
    }
}

impl Place {
    /// The words on screen, which wait for the pose they describe.
    fn shown(&self) -> &str {
        self.actor.words(self.member.state, self.member.words()).1
    }
}

/// Something one agent gives to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandOff {
    /// Identifier of the giver.
    pub from: String,
    /// Identifier of the receiver.
    pub to: String,
    /// What is passed on, such as "Survey notes".
    pub what: String,
}

/// What happened in a [`CompanionCrew`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrewEvent {
    /// Another member was selected, by its identifier.
    Selected(String),
    /// The selected member was opened with a second press or Enter.
    Opened(String),
    /// A hand-off reached its receiver.
    Arrived(HandOff),
}

#[derive(Debug)]
struct Place {
    member: CrewMember,
    actor: Actor,
    /// Time left in which the member is pleased about what it got.
    pleased: f32,
}
impl Place {
    fn new(member: CrewMember) -> Self {
        let member = shortened(member);
        let mut actor = Actor::new(&member.name);
        if let Some(species) = member.species {
            actor.species = species;
        }
        actor.begin(member.state);
        Self {
            member,
            actor,
            pleased: 0.,
        }
    }
}

/// `member` with names and words of a length that can be shown.
fn shortened(member: CrewMember) -> CrewMember {
    CrewMember {
        name: held(member.name, MAX_LINE),
        status: member.status.map(|s| held(s, MAX_LINE)),
        ..member
    }
}

/// Of members with the same identifier only the first counts: events could not tell them apart.
fn distinct(members: impl IntoIterator<Item = CrewMember>) -> impl Iterator<Item = CrewMember> {
    let mut seen = std::collections::HashSet::new();
    members
        .into_iter()
        .filter(move |m| seen.insert(m.id.clone()))
}

/// Several agents' characters on one floor, each busy with its own work.
///
/// Every member shows its name and what it is doing. [`Self::hand_off`] sends a folder flying
/// from one to another: both watch it, the receiver is pleased, and a line beneath says who gave
/// what to whom. The row wraps when there is no room, and it is one tab stop: arrow keys move
/// the selection, Enter opens the selected agent, and a letter jumps to the next name that
/// starts with it.
///
/// With reduced motion a hand-off arrives at once and only the line reports it.
///
/// ```
/// use rusty_gui::{CompanionCrew, CompanionState, CrewEvent, CrewMember};
/// let mut crew = CompanionCrew::new([
///     CrewMember::new("a", "Juniper").with_state(CompanionState::Working),
///     CrewMember::new("b", "Marlow").with_status("Waiting for notes"),
/// ]);
/// crew.hand_off("a", "b", "Survey notes");
/// while let Some(event) = crew.take_event() {
///     if let CrewEvent::Opened(id) = event {
///         println!("open {id}");
///     }
/// }
/// ```
#[derive(Debug)]
pub struct CompanionCrew {
    id: WidgetId,
    note_id: WidgetId,
    places: Vec<Place>,
    targets: Targets,
    selected: Option<String>,
    waiting: VecDeque<HandOff>,
    /// The hand-off in the air and its time.
    flying: Option<(HandOff, f32)>,
    note: String,
    note_left: f32,
    events: VecDeque<CrewEvent>,
    bounds: Rect,
    note_rect: Rect,
    motion: bool,
    folder: GeometryCache,
}
impl CompanionCrew {
    /// A crew in this order. Of members with the same identifier the first is taken.
    #[must_use]
    pub fn new(members: impl IntoIterator<Item = CrewMember>) -> Self {
        Self {
            id: WidgetId::next(),
            note_id: WidgetId::next(),
            places: distinct(members).map(Place::new).collect(),
            targets: Targets::default(),
            selected: None,
            waiting: VecDeque::new(),
            flying: None,
            note: String::new(),
            note_left: 0.,
            events: VecDeque::new(),
            bounds: Rect::ZERO,
            note_rect: Rect::ZERO,
            motion: true,
            folder: GeometryCache::new(),
        }
    }
    /// Selects a member from the start.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        self.select(Some(id));
        self
    }
    /// Replaces the crew. Members that stay keep their pose, their selection and the keyboard,
    /// wherever they stand now, and a new state blends in. A hand-off from or to somebody who
    /// left is dropped without an event.
    pub fn set_members(&mut self, members: impl IntoIterator<Item = CrewMember>) {
        let before: Vec<String> = self.places.iter().map(|p| p.member.id.clone()).collect();
        let mut old: Vec<Option<Place>> = std::mem::take(&mut self.places)
            .into_iter()
            .map(Some)
            .collect();
        self.places = distinct(members)
            .map(|member| {
                let member = shortened(member);
                let kept = old
                    .iter_mut()
                    .find(|p| {
                        p.as_ref().is_some_and(|p| {
                            p.member.id == member.id
                                && p.member.name == member.name
                                && p.member.species == member.species
                        })
                    })
                    .and_then(Option::take);
                match kept {
                    Some(mut place) => {
                        if place.pleased <= 0. {
                            place.actor.set_state(member.state);
                        }
                        place.member = member;
                        place
                    }
                    None => Place::new(member),
                }
            })
            .collect();
        let moved: Vec<Option<usize>> = self
            .places
            .iter()
            .map(|p| before.iter().position(|id| *id == p.member.id))
            .collect();
        self.targets.reorder(&moved);
        if self
            .selected
            .as_deref()
            .is_some_and(|id| self.position(id).is_none())
        {
            self.selected = None;
        }
        let places = &self.places;
        let here = |id: &str| places.iter().any(|p| p.member.id == id);
        self.waiting.retain(|h| here(&h.from) && here(&h.to));
        self.flying.take_if(|(h, _)| !here(&h.from) || !here(&h.to));
    }
    /// Changes what one member does. Unknown identifiers are ignored.
    pub fn set_state(&mut self, id: &str, state: CompanionState, status: Option<&str>) {
        if let Some(place) = self.places.iter_mut().find(|p| p.member.id == id) {
            place.member.state = state;
            place.member.status = status.map(|s| held(s, MAX_LINE));
            if place.pleased <= 0. {
                place.actor.set_state(state);
            }
        }
    }
    /// The crew as shown.
    pub fn members(&self) -> impl Iterator<Item = &CrewMember> {
        self.places.iter().map(|p| &p.member)
    }
    /// Selects a member, or none.
    pub fn select(&mut self, id: Option<&str>) {
        self.selected = id
            .filter(|id| self.position(id).is_some())
            .map(str::to_owned);
        // The keyboard goes on from the selected member.
        self.targets.active = None;
    }
    /// Identifier of the selected member.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    /// Sends `what` from one member to another. Several hand-offs follow one after the other.
    /// Returns `false` when either is not in the crew or both are the same.
    pub fn hand_off(&mut self, from: &str, to: &str, what: impl Into<String>) -> bool {
        if from == to || self.position(from).is_none() || self.position(to).is_none() {
            return false;
        }
        let item = HandOff {
            from: from.to_owned(),
            to: to.to_owned(),
            what: held(what, MAX_LINE),
        };
        if self.waiting.len() >= MOST_WAITING {
            if let Some(first) = self.waiting.pop_front() {
                self.arrive(first);
            }
        }
        self.waiting.push_back(item);
        true
    }
    /// Whether something is in the air or about to be.
    #[must_use]
    pub fn is_handing_off(&self) -> bool {
        self.flying.is_some() || !self.waiting.is_empty()
    }
    /// The oldest event not yet taken.
    pub fn take_event(&mut self) -> Option<CrewEvent> {
        self.events.pop_front()
    }

    /// Member the keyboard is on.
    fn current(&self) -> usize {
        self.targets
            .active
            .or_else(|| self.selected.as_deref().and_then(|id| self.position(id)))
            .unwrap_or(0)
    }
    fn position(&self, id: &str) -> Option<usize> {
        self.places.iter().position(|p| p.member.id == id)
    }
    fn name(&self, id: &str) -> &str {
        self.position(id)
            .map_or("", |i| &self.places[i].member.name)
    }
    fn emit(&mut self, event: CrewEvent) {
        self.events.push_back(event);
        // A host that never asks keeps only the newest.
        while self.events.len() > 64 {
            self.events.pop_front();
        }
    }
    fn arrive(&mut self, item: HandOff) {
        self.note = format!(
            "{} gave {} to {}",
            agent_name(self.name(&item.from)),
            one_line(&item.what),
            agent_name(self.name(&item.to)),
        );
        self.note_left = NOTE_MS;
        if let Some(i) = self.position(&item.to) {
            let place = &mut self.places[i];
            if self.motion {
                place.pleased = PLEASED_MS;
                place.actor.set_state(CompanionState::Happy);
            }
        }
        self.emit(CrewEvent::Arrived(item));
    }
    /// Starts the next hand-off, or delivers it at once when nothing may move.
    fn proceed(&mut self) {
        while self.flying.is_none() {
            let Some(next) = self.waiting.pop_front() else {
                return;
            };
            if self.motion {
                self.flying = Some((next, 0.));
            } else {
                self.arrive(next);
            }
        }
    }
    fn choose(&mut self, i: usize) {
        let Some(place) = self.places.get(i) else {
            return;
        };
        let id = place.member.id.clone();
        if self.selected.as_deref() == Some(&id) {
            self.emit(CrewEvent::Opened(id));
        } else {
            self.selected = Some(id.clone());
            self.emit(CrewEvent::Selected(id));
        }
    }

    fn cell(ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let s = t.spacing;
        let side = CompanionSize::Md.side(t);
        Size::new(
            // Three abreast on a phone.
            side + if ctx.compact { s.s2 } else { s.s6 },
            side + 2. * s.s2 + s.s1 + 2. * font::line_height(t.type_scale.label),
        )
    }
    fn note_height(ctx: &UiContext<'_>) -> f32 {
        font::line_height(ctx.theme.type_scale.label) + ctx.theme.spacing.s2
    }
    fn gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1
        }
    }
    fn plan(&self, origin: Point, width: f32, ctx: &UiContext<'_>) -> (Vec<Rect>, Size) {
        let cell = Self::cell(ctx);
        let gap = Self::gap(ctx);
        let n = self.places.len();
        if n == 0 {
            return (
                Vec::new(),
                Size::new(
                    cell.width * 2.,
                    font::line_height(ctx.theme.type_scale.copy),
                ),
            );
        }
        let fit = if width.is_finite() {
            (((width + gap) / (cell.width + gap) + 0.001) as usize).max(1)
        } else {
            n
        };
        let columns = fit.min(n);
        // A narrow place still shows whole characters: cells give up their margin first.
        let w = cell.width.min(width.max(1.));
        let rects = (0..n)
            .map(|i| {
                Rect::new(
                    origin.x + (i % columns) as f32 * (w + gap),
                    origin.y + (i / columns) as f32 * (cell.height + gap),
                    w,
                    cell.height,
                )
            })
            .collect();
        let rows = n.div_ceil(columns) as f32;
        (
            rects,
            Size::new(
                columns as f32 * (w + gap) - gap,
                rows * (cell.height + gap) - gap + Self::note_height(ctx),
            ),
        )
    }
    fn figure(cell: Rect, ctx: &UiContext<'_>) -> Rect {
        let s = ctx.theme.spacing;
        let side = CompanionSize::Md
            .side(ctx.theme)
            .min((cell.width - s.s1).max(0.));
        Rect::new(cell.center().x - side * 0.5, cell.y + s.s2, side, side)
    }
    /// The folder on its way, slightly turned toward where it goes.
    fn folder(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let (item, ms) = self.flying.as_ref()?;
        let from = *self.targets.rects.get(self.position(&item.from)?)?;
        let to = *self.targets.rects.get(self.position(&item.to)?)?;
        let (a, b) = (Self::figure(from, ctx), Self::figure(to, ctx));
        let t = (ms / FLIGHT_MS).clamp(0., 1.);
        let eased = if t < 0.5 {
            2. * t * t
        } else {
            1. - 2. * (1. - t).powi(2)
        };
        // From hand to hand, over the heads and never above the widget.
        let (y0, y1) = (a.y + a.height * 0.62, b.y + b.height * 0.62);
        let side = ctx.theme.spacing.s6;
        let lift = a.height * 0.52;
        let y = y0 + (y1 - y0) * eased - lift * (t * PI).sin();
        // It leaves the hand nearer to the receiver and ends in the nearer one there.
        let toward = (b.x - a.x).signum() * a.width * 0.3;
        let (x0, x1) = (a.center().x + toward, b.center().x - toward);
        let x = x0 + (x1 - x0) * eased;
        let grow = Motion::ease_enter((t * 6.).min(1.).min((1. - t) * 6. + 0.25).clamp(0., 1.));
        let side = side * (0.4 + 0.6 * grow);
        Some(Rect::new(
            x - side * 0.5,
            (y - side * 0.5).max(self.bounds.y),
            side,
            side,
        ))
    }
    fn watch(&mut self, ctx: &UiContext<'_>) {
        let motion = &ctx.theme.motion;
        let target = self.folder(ctx).map(|r| r.center());
        let ends = self
            .flying
            .as_ref()
            .map(|(item, _)| (item.from.clone(), item.to.clone()));
        for (i, place) in self.places.iter_mut().enumerate() {
            let Some(&cell) = self.targets.rects.get(i) else {
                continue;
            };
            let part = ends
                .as_ref()
                .is_some_and(|(a, b)| *a == place.member.id || *b == place.member.id);
            place
                .actor
                .look(Self::figure(cell, ctx), target.filter(|_| part), motion);
        }
    }
    fn paint_folder(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let Some(area) = self.folder(ctx) else {
            return;
        };
        let inks = Inks::new(ctx.theme, 3, 0);
        let mut digest = Digest::new(1);
        digest.inks(&inks);
        digest.add((area.width * 4.) as u64);
        picture(c, &self.folder, area, digest, ctx, |frame| {
            super::reaction::centered(frame, area, |pen| {
                pen.shape(&slab(-38., -30., 34., 24., 7.), inks.shade, inks.line);
                pen.shape(&slab(-26., -26., 52., 36., 3.), inks.paper, inks.line);
                pen.shape(&slab(-40., -16., 80., 50., 8.), inks.body, inks.line);
                pen.stroke(
                    &super::ink::polyline(&[(-24., 20.), (2., 20.)]),
                    pen.weight,
                    inks.shade,
                );
                pen.fill(&super::ink::star(pt(22., 6.), 9., 3.6, 4, 0.), inks.shine);
            });
        });
    }
}
impl Widget for CompanionCrew {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.motion && self.is_handing_off()
            || self.note_left > 0.
            || self.places.iter().any(|p| p.actor.is_active())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let quick = self.flying.is_some() || self.places.iter().any(|p| p.actor.is_blending());
        let moving = self.is_handing_off() || self.places.iter().any(|p| p.actor.is_active());
        if quick || !self.wants_tick() {
            None
        } else if moving {
            Some(FRAME_MS)
        } else {
            // Only the end of the line about the last hand-off is awaited.
            Some(NOTE_CHECK_MS)
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(self.plan(Point::ZERO, c.max_width, ctx).1)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        self.bounds = r;
        self.motion = !t.motion.reduced;
        self.proceed();
        let (rects, size) = self.plan(Point::new(r.x, r.y), r.width, ctx);
        let n = rects.len();
        self.targets.set(rects, vec![true; n]);
        self.targets.active = (n > 0).then(|| self.current().min(n - 1));
        let line = font::line_height(t.type_scale.label);
        self.note_rect = Rect::new(
            r.x + t.spacing.s2,
            r.y + size.height - line,
            (size.width.min(r.width) - 2. * t.spacing.s2).max(0.),
            line,
        );
        for place in &mut self.places {
            place.actor.sync(&t.motion);
            if !self.motion && place.pleased > 0. {
                place.pleased = 0.;
                place.actor.set_state(place.member.state);
            }
            place.actor.say(place.member.state, place.member.words());
        }
        self.watch(ctx);
        let mut nodes: Vec<LayoutNode> = self
            .places
            .iter()
            .enumerate()
            .map(|(i, place)| {
                let m = &place.member;
                LayoutNode::new(
                    self.targets.ids[i],
                    agent_name(&m.name).into_owned(),
                    WidgetRole::Control,
                    self.targets.rects[i],
                )
                .with_contrast(p.muted, p.surface, false)
                .with_semantics(
                    Semantics::new(AccessRole::ListBoxOption)
                        .named(agent_name(&m.name).into_owned())
                        .described(one_line(place.shown()).into_owned())
                        .selected(self.selected.as_deref() == Some(&m.id)),
                )
            })
            .collect();
        if self.places.is_empty() {
            nodes.push(LayoutNode::new(
                self.note_id,
                "No agents yet",
                WidgetRole::Text,
                r,
            ));
        } else {
            nodes.push(
                LayoutNode::new(
                    self.note_id,
                    "Last hand-off",
                    WidgetRole::Text,
                    self.note_rect,
                )
                .with_semantics(
                    Semantics::new(AccessRole::Status)
                        .named("Last hand-off")
                        .with_text_value(self.note.clone())
                        .live(LivePoliteness::Polite),
                ),
            );
        }
        LayoutNode::new(self.id, "Agents", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::ListBox).named("Agents"))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        if self.places.is_empty() {
            text_in(
                c,
                self.bounds,
                "No agents yet",
                t.type_scale.copy,
                FontWeight::Regular,
                p.muted,
                true,
            );
            return;
        }
        let radii = CornerRadii::all(t.radii.xl);
        for (i, place) in self.places.iter().enumerate() {
            let Some(&cell) = self.targets.rects.get(i) else {
                continue;
            };
            let selected = self.selected.as_deref() == Some(&place.member.id);
            let (hover, down) = (
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
            );
            if down || selected || hover {
                c.fill_rounded_rect(cell, radii, if down { p.press } else { p.hover });
            }
            if selected {
                c.stroke_rounded_rect(cell, radii, t.input_border_width(), p.accent_ink);
            }
            let figure = Self::figure(cell, ctx);
            place.actor.paint(c, figure, ctx);
            let line = font::line_height(t.type_scale.label);
            let text = |row: f32| {
                Rect::new(
                    cell.x + t.spacing.s1,
                    figure.bottom() + t.spacing.s1 + row * line,
                    (cell.width - 2. * t.spacing.s1).max(0.),
                    line,
                )
            };
            line_label(
                c,
                text(0.),
                &agent_name(&place.member.name),
                t.type_scale.label,
                if selected {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Medium
                },
                p.text,
                true,
            );
            line_label(
                c,
                text(1.),
                &one_line(place.shown()),
                t.type_scale.label,
                FontWeight::Regular,
                p.muted,
                true,
            );
            self.targets.ring(c, i, radii, self.id, ctx);
        }
        if self.note_left > 0. {
            line_label(
                c,
                self.note_rect,
                &self.note,
                t.type_scale.label,
                FontWeight::Regular,
                p.muted,
                true,
            );
        }
        self.paint_folder(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.motion = !ctx.theme.motion.reduced;
        let mut r = EventResponse::IGNORED;
        match *e {
            Event::Tick { dt_ms } => {
                let dt = if dt_ms.is_finite() { dt_ms.max(0.) } else { 0. };
                self.proceed();
                if let Some((item, ms)) = &mut self.flying {
                    *ms += dt;
                    r.needs_repaint = true;
                    if *ms >= FLIGHT_MS {
                        let item = item.clone();
                        self.flying = None;
                        self.arrive(item);
                        self.proceed();
                    }
                } else if self.note_left > 0. {
                    self.note_left -= dt;
                    if self.note_left <= 0. {
                        // So that the same hand-off is news the next time.
                        self.note.clear();
                        r.needs_repaint = true;
                    }
                }
                self.watch(ctx);
                for place in &mut self.places {
                    if place.pleased > 0. {
                        place.pleased -= dt;
                        if place.pleased <= 0. {
                            place.actor.set_state(place.member.state);
                        }
                    }
                    r.needs_repaint |= place.actor.advance(dt, &ctx.theme.motion);
                }
            }
            Event::KeyDown { key: Key::Tab, .. } => return r,
            Event::KeyDown { key, modifiers, .. }
                if ctx.is_focused(self.id) && !self.places.is_empty() =>
            {
                let n = self.places.len();
                let here = self.current();
                // Cells of one row share their top.
                let top = self.targets.rects.first().map_or(0., |r| r.y);
                let columns = self
                    .targets
                    .rects
                    .iter()
                    .take_while(|r| r.y == top)
                    .count()
                    .max(1);
                let next = match key {
                    Key::ArrowRight => (here + 1).min(n - 1),
                    Key::ArrowLeft => here.saturating_sub(1),
                    Key::ArrowDown => {
                        if here + columns < n {
                            here + columns
                        } else {
                            here
                        }
                    }
                    Key::ArrowUp => here.checked_sub(columns).unwrap_or(here),
                    Key::Home => 0,
                    Key::End => n - 1,
                    Key::Enter | Key::Character(' ') => {
                        self.targets.active = Some(here);
                        self.choose(here);
                        return EventResponse {
                            request_tick: self.wants_tick(),
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                    Key::Character(ch) if !modifiers.ctrl && !modifiers.meta && !modifiers.alt => {
                        let found = (1..=n).map(|k| (here + k) % n).find(|&i| {
                            self.places[i]
                                .member
                                .name
                                .chars()
                                .next()
                                .is_some_and(|c| c.to_lowercase().eq(ch.to_lowercase()))
                        });
                        let Some(found) = found else {
                            return r;
                        };
                        found
                    }
                    _ => return r,
                };
                self.targets.active = Some(next);
                if self.selected.as_deref() != Some(&self.places[next].member.id) {
                    self.choose(next);
                }
                r = EventResponse::HANDLED_REPAINT;
            }
            _ => {
                let (response, picked) = self.targets.handle(e, self.id, ctx, true);
                r = response;
                if let Some(i) = picked {
                    self.choose(i);
                }
                if matches!(e, Event::PointerMove(_)) {
                    if let Some(place) = self.targets.hover.and_then(|i| self.places.get_mut(i)) {
                        place.actor.stir();
                    }
                }
            }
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
        if let Some(i) = self.targets.index_of(target) {
            self.targets.active = Some(i);
            let at = self.targets.rects[i].center();
            return part_action(self, at, action, ctx);
        }
        keyboard_action(self, target, action, ctx)
    }
}
