//! Characters and reactions: each sample above the control that puts it to work.
use super::*;
use rusty_gui::input::RouteItem;

/// A widget with one control beneath it. `react` carries what happened from one to the other and
/// returns whether anything did.
pub(crate) struct Pair<A, B> {
    id: WidgetId,
    pub(crate) top: A,
    pub(crate) below: B,
    rects: [Rect; 2],
    router: Router<bool>,
    react: fn(&mut A, &mut B, &mut usize) -> bool,
    /// How often `react` did something, for samples that go round.
    turn: usize,
}
impl<A: Widget, B: Widget> Pair<A, B> {
    fn new(top: A, below: B, react: fn(&mut A, &mut B, &mut usize) -> bool) -> Self {
        Self {
            id: WidgetId::next(),
            top,
            below,
            rects: [Rect::ZERO; 2],
            router: Router::new(),
            react,
            turn: 0,
        }
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focus = self
            .router
            .focused()
            .map(|&top| if top { self.top.id() } else { self.below.id() });
        self.router.paint_ctx(self.id, focus, ctx)
    }
    fn settle(&mut self, mut r: EventResponse) -> EventResponse {
        if (self.react)(&mut self.top, &mut self.below, &mut self.turn) {
            r.needs_repaint = true;
        }
        r.request_tick |= self.wants_tick();
        r
    }
}
impl<A: Widget, B: Widget> Widget for Pair<A, B> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.top.wants_tick() || self.below.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let room = Constraints::loose(Size::new(c.max_width, f32::INFINITY));
        let (a, b) = (self.top.measure(room, ctx), self.below.measure(room, ctx));
        c.constrain(Size::new(
            a.width.max(b.width),
            a.height + ctx.theme.spacing.s3 + b.height,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let room = Constraints::loose(Size::new(r.width, f32::INFINITY));
        let (a, b) = (self.top.measure(room, ctx), self.below.measure(room, ctx));
        self.rects = [
            Rect::new(r.x, r.y, a.width, a.height),
            Rect::new(
                r.x,
                r.y + a.height + ctx.theme.spacing.s3,
                b.width,
                b.height,
            ),
        ];
        let child = self.child(ctx);
        let nodes = vec![
            self.top.layout(self.rects[0], &child),
            self.below.layout(self.rects[1], &child),
        ];
        LayoutNode::new(self.id, "Sample", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child = self.child(ctx);
        self.below.paint(c, &child);
        // A flourish may leave the bounds of the widget it belongs to.
        self.top.paint(c, &child);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut items = [
            RouteItem::leaf(true, self.rects[0], &mut self.top),
            RouteItem::leaf(false, self.rects[1], &mut self.below),
        ];
        super::stage::entered(&mut self.router, self.id, &mut items, e, ctx);
        let r = self.router.route(self.id, &mut items, e, ctx);
        self.settle(r)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.child(ctx);
        let mut r = self.top.handle_accessibility_action(target, action, &child);
        let top = r.handled || r.request_focus;
        if !top {
            r = self
                .below
                .handle_accessibility_action(target, action, &child);
        }
        if r.request_focus {
            self.router.set_focused(Some(top));
        }
        self.settle(r)
    }
}

fn button(label: &str) -> Button {
    Button::new(label).with_variant(ButtonVariant::Secondary)
}

/// One character and a button that walks it through its states.
pub(crate) fn companion() -> Pair<Companion, Button> {
    Pair::new(
        Companion::new("Juniper")
            .with_species(Species::Sprout)
            .with_size(CompanionSize::Lg),
        button("Next state"),
        |who, next, turn| {
            let go = next.was_clicked();
            if go {
                *turn = (*turn + 1) % CompanionState::ALL.len();
                who.set_state(CompanionState::ALL[*turn]);
            }
            go
        },
    )
}

/// A question with quick answers.
pub(crate) fn conversation() -> Pair<CompanionBubble, Button> {
    let talk = CompanionBubble::new(Companion::new("Wisp").with_species(Species::Puff))
        .with_text("All tests pass. Shall I open the pull request?")
        .with_answers(["Yes, open it", "Show me first"]);
    Pair::new(talk, button("Ask again"), |talk, again, _| {
        if let Some(answer) = talk.take_answer() {
            talk.say(if answer.starts_with("Yes") {
                "Done! It is waiting for a review."
            } else {
                "Here is the change: two files, forty lines."
            });
            talk.set_state(CompanionState::Happy);
            return true;
        }
        let go = again.was_clicked();
        if go {
            talk.set_answers(["Yes, open it", "Show me first"]);
            talk.say("All tests pass. Shall I open the pull request?");
        }
        go
    })
}

/// Three agents and a button that hands work on.
pub(crate) fn crew() -> Pair<CompanionCrew, Button> {
    Pair::new(
        CompanionCrew::new([
            CrewMember::new("plan", "Juniper")
                .with_species(Species::Sprout)
                .with_state(CompanionState::Thinking)
                .with_status("Planning"),
            CrewMember::new("write", "Marlow")
                .with_species(Species::Moth)
                .with_state(CompanionState::Working)
                .with_status("Writing"),
            CrewMember::new("check", "Hazel")
                .with_species(Species::Glimmer)
                .with_state(CompanionState::Listening)
                .with_status("Testing"),
        ])
        .with_selected("plan"),
        button("Hand over"),
        |crew, give, turn| {
            while crew.take_event().is_some() {}
            let go = give.was_clicked();
            if go {
                let ids = ["plan", "write", "check"];
                crew.hand_off(ids[*turn % 3], ids[(*turn + 1) % 3], "the test plan");
                *turn += 1;
            }
            go
        },
    )
}

/// A message, what people think of it and the burst when somebody reacts.
pub(crate) fn reactions() -> Pair<ReactionBurst<Notice>, ReactionPicker> {
    Pair::new(
        ReactionBurst::new(Notice::new(
            "Marlow",
            "The survey is finished and the map is online.",
        )),
        ReactionPicker::new(Reaction::ALL).with_count(Reaction::Cheer, 2, false),
        |message, picker, turn| {
            let Some(change) = picker.take_change() else {
                return false;
            };
            if change.added {
                *turn += 1;
                message.burst(change.reaction, change.at, *turn as u64);
            }
            true
        },
    )
}

/// A goal that was reached earlier, to play again.
pub(crate) fn celebration() -> Pair<Celebration, Button> {
    Pair::new(
        Celebration::new("Survey finished")
            .with_detail("84 observations in the atlas")
            .with_agent("Hazel")
            .settled(),
        button("Celebrate again"),
        |done, again, _| {
            let go = again.was_clicked();
            if go {
                done.replay();
            }
            go
        },
    )
}

/// A character on the edge of a field, which covers its eyes on request.
pub(crate) fn field() -> Pair<CompanionPeek<TextBox>, Switch> {
    Pair::new(
        CompanionPeek::new(
            "Wren",
            TextBox::new()
                .with_label("Message")
                .with_placeholder("Message Wren"),
        ),
        Switch::new("Cover its eyes"),
        |peek, cover, _| {
            let changed = peek.are_eyes_covered() != cover.is_on();
            peek.set_eyes_covered(cover.is_on());
            changed
        },
    )
}

/// How sure the agent is, moved by a slider.
pub(crate) fn mood() -> Pair<MoodMeter, Slider> {
    Pair::new(
        MoodMeter::new(MoodScale::Confidence, 0.7).with_reasons([
            MoodReason::up("Three sources agree"),
            MoodReason::down("The newest one is from last spring"),
        ]),
        Slider::new(0., 1., 0.7)
            .with_label("Confidence")
            .with_step(0.05),
        |mood, slider, _| {
            let changed = mood.value() != slider.value();
            if changed {
                mood.set_value(slider.value());
            }
            changed
        },
    )
}

/// A name for commands and files, the caption in the gallery and the sample.
pub(crate) type Sample = (&'static str, &'static str, fn() -> Box<dyn Widget>);

/// The left column of the gallery, then the right one.
pub(crate) const SAMPLES: [Sample; 7] = [
    ("companion", "Companion", || Box::new(companion())),
    ("companion-bubble", "Conversation", || {
        Box::new(conversation())
    }),
    ("companion-peek", "Message field", || Box::new(field())),
    ("mood-meter", "Confidence", || Box::new(mood())),
    ("companion-crew", "Crew", || Box::new(crew())),
    ("reactions", "Reactions", || Box::new(reactions())),
    ("celebration", "Goal reached", || Box::new(celebration())),
];

pub(super) fn page() -> Page {
    let mut page = [vec![], vec![]];
    for (i, (_, title, make)) in SAMPLES.into_iter().enumerate() {
        // Animated, so it only runs while it is on screen.
        let row = full(Item::Ambient(make(), Rect::ZERO));
        page[usize::from(i > 3)].push(panel(title, vec![row]));
    }
    page
}
