//! One scripted run. The clock only advances on host ticks after a person presses Play.
//! At the crossing even a late frame must stop, leaving the decision to the person.
use rusty_gui::{AccessAction, prelude::*};

const ASK: u64 = 6000;
const END: u64 = 10000;
const CALLS: [(&str, u64, u64); 3] = [
    ("Compare crossings", 0, ASK),
    ("Read the ferry board", 400, 3800),
    ("Check the footpath", 1800, 5600),
];

fn plan() -> Plan {
    Plan::new("Route plan").with_steps(vec![
        PlanStep::new("Compare crossings", ActivityState::Queued),
        PlanStep::new("Ask which way to go", ActivityState::Queued),
        PlanStep::new("Check the arrival time", ActivityState::Queued),
    ])
}

fn answer(walk: bool) -> RetrievalView {
    let (sentence, source, quote) = if walk {
        (
            "Walk over the footbridge at 11:10 to reach the lighthouse by 11:45.",
            "Trail notes",
            "Allow 35 minutes from the footbridge to the lighthouse.",
        )
    } else {
        (
            "Take the west ferry at 11:10 to reach the lighthouse by 11:30.",
            "Ferry board",
            "West pier to Lighthouse Point · 11:10–11:30.",
        )
    };
    RetrievalView::new(
        "Lighthouse by noon?",
        vec![
            Passage::new("route", source, quote)
                .with_use(PassageUse::Used(1))
                .with_score(0.96),
            Passage::new(
                "hours",
                "Keeper’s log",
                "The lighthouse opens to visitors at 11:00.",
            )
            .with_use(PassageUse::Read)
            .with_score(0.74),
        ],
    )
    .with_claim(sentence, [1])
}

struct Run {
    body: Column,
    display: Shared<Pages>,
    play: Shared<Button>,
    clock: Shared<Text>,
    plan: Shared<Plan>,
    calls: Shared<ToolWaterfall>,
    card: Shared<HandoffCard>,
    crossing: Shared<SegmentedControl>,
    stage: Shared<Pages>,
    answer: Shared<RetrievalView>,
    source: Shared<Text>,
    back: Shared<Button>,
    usage: Shared<UsageStream>,
    ms: f32,
    playing: bool,
    decided: bool,
}

pub(super) fn sample() -> Box<dyn Widget> {
    let fill = Sizing::new(Length::Fill, Length::Shrink);
    let play = shared(Button::new("Play").with_variant(ButtonVariant::Primary));
    let clock = shared(Text::new("0:00 / 0:10").with_tab_stop(false));
    let plan = shared(plan());
    let calls = shared(ToolWaterfall::new(vec![]));
    let card = shared(briefing());
    let crossing = shared(options());
    let answer = shared(answer(false));
    let usage = shared(brief());
    let source = shared(Text::new(""));
    let back = shared(Button::new("Back to answer"));
    let stage = shared(
        Pages::new()
            .push("calls", calls.clone())
            .push("wait", card.clone())
            .push(
                "choose",
                Column::new()
                    .push_sized(crossing.clone(), fill)
                    .push_sized(card.clone(), fill),
            )
            .push("answer", answer.clone())
            .push(
                "source",
                Column::new()
                    .push(back.clone())
                    .push_sized(source.clone(), fill),
            ),
    );
    let header = Row::new()
        .with_align(Alignment::Center)
        .push_sized(
            Text::new("Cross the inlet")
                .weight(FontWeight::SemiBold)
                .with_tab_stop(false),
            fill,
        )
        .push(clock.clone())
        .push(play.clone());
    let ready = Column::new()
        .push_sized(Inlet(WidgetId::next(), Rect::ZERO), fill)
        .push_sized(
            Text::new("Can I reach the lighthouse by noon?")
                .weight(FontWeight::SemiBold)
                .with_tab_stop(false),
            fill,
        )
        .push_sized(plan.clone(), fill);
    let live = Column::new()
        .push_sized(plan.clone(), fill)
        .push_sized(stage.clone(), fill)
        .push_sized(usage.clone(), fill);
    let display = shared(Pages::new().push("ready", ready).push("live", live));
    let body = Column::new()
        .push_sized(header, fill)
        .push_sized(display.clone(), fill);
    Box::new(Run {
        body,
        display,
        play,
        clock,
        plan,
        calls,
        card,
        crossing,
        stage,
        answer,
        usage,
        source,
        back,
        ms: 0.,
        playing: false,
        decided: false,
    })
}

fn briefing() -> HandoffCard {
    HandoffCard::new("Scout", "Which crossing would you like?")
        .with_progress("Both reach the lighthouse before noon.")
        .with_next("Choose the 20-minute ferry or the 35-minute walk.")
}

fn options() -> SegmentedControl {
    SegmentedControl::new(vec![
        SegmentOption::new("boat", "West ferry"),
        SegmentOption::new("walk", "Footbridge"),
    ])
    .with_label("Crossing")
}

fn brief() -> UsageStream {
    UsageStream::new(vec![UsageTurn::new("Plan the trip", 252, 64, Some(1200))])
}

impl Run {
    fn play(&mut self) {
        if self.ms as u64 == END || self.waiting() {
            self.ms = 0.;
            self.decided = false;
            *self.plan.borrow_mut() = plan();
            *self.card.borrow_mut() = briefing();
            *self.crossing.borrow_mut() = options();
            *self.usage.borrow_mut() = brief();
            self.clock.borrow_mut().set_text("0:00 / 0:10");
        }
        if self.ms == 0. && !self.playing {
            self.stage.borrow_mut().show("calls");
            self.plan
                .borrow_mut()
                .set_step_state(0, ActivityState::Working);
            self.display.borrow_mut().show("live");
            *self.calls.borrow_mut() =
                ToolWaterfall::new(vec![ToolSpan::new(CALLS[0].0, 0, 0, ToolState::Running)]);
        }
        self.playing = !self.playing;
        let mut play = self.play.borrow_mut();
        play.set_label(if self.playing { "Pause" } else { "Play" });
        play.set_variant(if self.playing {
            ButtonVariant::Secondary
        } else {
            ButtonVariant::Primary
        });
    }
    fn waiting(&self) -> bool {
        self.ms as u64 == ASK && !self.decided
    }

    fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        let before = self.ms as u64;
        let limit = if self.decided { END } else { ASK };
        self.ms = (self.ms + dt.max(0.)).min(limit as f32);
        let now = self.ms as u64;
        let interval = if reduced { 1000 } else { 100 };
        if before / interval == now / interval {
            return false;
        }
        if before / 1000 != now / 1000 {
            self.clock
                .borrow_mut()
                .set_text(format!("0:{:02} / 0:10", now / 1000));
        }
        if self.decided {
            self.calls.borrow_mut().update(
                CALLS.len(),
                now - ASK,
                if now == END {
                    ToolState::Completed
                } else {
                    ToolState::Running
                },
            );
        } else {
            let mut calls = self.calls.borrow_mut();
            let recorded = calls.elapsed_ms();
            for (i, (name, start, end)) in CALLS.into_iter().enumerate() {
                if now < start {
                    continue;
                }
                if recorded < start {
                    calls.push(ToolSpan::new(name, start, 0, ToolState::Running).under(0));
                }
                calls.update(
                    i,
                    now.min(end) - start,
                    if now >= end {
                        ToolState::Completed
                    } else {
                        ToolState::Running
                    },
                );
            }
        }
        if now == limit {
            self.playing = false;
            let mut plan = self.plan.borrow_mut();
            let mut play = self.play.borrow_mut();
            if self.waiting() {
                plan.set_step_state(0, ActivityState::Done);
                plan.set_step_state(1, ActivityState::NeedsInput);
                self.usage.borrow_mut().push(UsageTurn::new(
                    "Compare crossings",
                    760,
                    128,
                    Some(3800),
                ));
                self.stage.borrow_mut().show("wait");
                play.set_label("Restart");
            } else {
                plan.set_step_state(2, ActivityState::Done);
                self.usage.borrow_mut().push(UsageTurn::new(
                    "Write the route",
                    345,
                    84,
                    Some(1900),
                ));
                self.stage.borrow_mut().show("answer");
                play.set_label("Replay");
                play.set_variant(ButtonVariant::Primary);
            }
        }
        true
    }
    fn after(&mut self, mut r: EventResponse) -> EventResponse {
        if self.play.borrow_mut().was_clicked() {
            self.play();
            r.needs_repaint = true;
        }
        let request = self.card.borrow_mut().take_request();
        if let Some(request) = request {
            self.card.borrow_mut().resolve(Ok(()));
            if request == HandoffRequest::TakeOver {
                self.stage.borrow_mut().show("choose");
            } else {
                self.decided = true;
                let walk = self.crossing.borrow().selected() == Some("walk");
                let check = if walk {
                    "Check walking time"
                } else {
                    "Check ferry arrival"
                };
                self.calls
                    .borrow_mut()
                    .push(ToolSpan::new(check, ASK, 0, ToolState::Running));
                *self.answer.borrow_mut() = answer(walk);
                self.plan
                    .borrow_mut()
                    .set_step_state(1, ActivityState::Done);
                self.plan
                    .borrow_mut()
                    .set_step_state(2, ActivityState::Working);
                self.stage.borrow_mut().show("calls");
                self.play();
            }
            r.needs_repaint = true;
        }
        if let Some(RetrievalEvent::Open(id)) = self.answer.borrow_mut().take_event() {
            let text = match (id.as_str(), self.crossing.borrow().selected()) {
                ("hours", _) => "Keeper’s log\nVisitors from 11:00 to 16:00. Last entry at 15:30.",
                (_, Some("walk")) => {
                    "Trail notes\nFrom the footbridge, follow the upper path past the cottages. Allow 35 minutes to the lighthouse."
                }
                _ => {
                    "Ferry board\nWest pier to Lighthouse Point\n10:10–10:30 · 11:10–11:30 · 12:10–12:30"
                }
            };
            self.source.borrow_mut().set_text(text);
            self.stage.borrow_mut().show("source");
            r.needs_repaint = true;
        }
        if self.back.borrow_mut().was_clicked() {
            self.stage.borrow_mut().show("answer");
            r.needs_repaint = true;
        }
        r.request_tick |= self.playing;
        r
    }
}

impl Widget for Run {
    fn id(&self) -> WidgetId {
        self.body.id()
    }
    fn measure(&self, l: Constraints, ctx: &UiContext<'_>) -> Size {
        self.body.measure(l, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.body
            .layout(r, ctx)
            .with_semantics(Semantics::new(AccessRole::Group).named("A run from start to end"))
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.body.paint(c, ctx);
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.playing.then_some(100.)
    }
    fn wants_tick(&self) -> bool {
        self.playing || self.body.wants_tick()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = self.body.handle_event(e, ctx);
        if let Event::Tick { dt_ms } = e {
            if self.playing {
                r.needs_repaint |= self.advance(*dt_ms, ctx.theme.motion.reduced);
            }
        }
        self.after(r)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let r = self.body.handle_accessibility_action(id, a, ctx);
        self.after(r)
    }
}

// The cover is only present before playback. Its little silhouettes use the same
// drawing coordinates in both densities. The stretch between the banks takes up the extra width.
struct Inlet(WidgetId, Rect);
impl Widget for Inlet {
    fn id(&self) -> WidgetId {
        self.0
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let unit = ctx.theme.spacing.s8;
        c.constrain(Size::new(
            c.max_width.min(unit * 20.),
            unit * if ctx.compact { 3. } else { 4. },
        ))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.1 = r;
        LayoutNode::new(self.id(), "Inlet", WidgetRole::Surface, r).with_semantics(
            Semantics::new(AccessRole::Image)
                .named("A ferry approaches the lighthouse across the inlet"),
        )
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.1;
        let p = &ctx.theme.palette;
        let u = (r.height / 96.).min(r.width / 244.);
        if u <= 0. {
            return;
        }
        let w = r.width / u;
        let at = |x: f32, y: f32| Point::new(r.x + x * u, r.center().y + (y - 48.) * u);
        let head = w * 0.79;
        let boat = w * 0.26;
        let sea = p.surface.mix(p.accent_ink, 0.16);
        let haze = p.surface.mix(p.muted, 0.23);
        let coast = p.surface.mix(p.muted, 0.60);
        let ink = p.text;
        let shape = |c: &mut Canvas<'_>, points: &[(f32, f32)], color| {
            c.fill_polygon(
                &points.iter().map(|&(x, y)| at(x, y)).collect::<Vec<_>>(),
                color,
            );
        };
        let line = |c: &mut Canvas<'_>, x, y, b, d, t: f32, color| {
            c.draw_line(at(x, y), at(b, d), t * u, color)
        };
        c.push_clip(r);
        // Distant headlands and a band of water.
        shape(
            c,
            &[
                (0., 44.),
                (boat, 57.),
                (w * 0.42, 52.),
                (w * 0.62, 66.),
                (0., 66.),
            ],
            haze,
        );
        shape(
            c,
            &[
                (0., 66.),
                (w, 66.),
                (w, 86.),
                (w * 0.67, 82.),
                (boat, 90.),
                (0., 84.),
            ],
            sea,
        );
        shape(
            c,
            &[(0., 56.), (boat * 0.45, 61.), (boat * 0.7, 69.), (0., 72.)],
            coast,
        );
        shape(
            c,
            &[
                (head - 54., 70.),
                (head - 28., 55.),
                (head - 10., 51.),
                (w, 45.),
                (w, 72.),
            ],
            coast,
        );
        shape(
            c,
            &[
                (head - 38., 70.),
                (head - 14., 64.),
                (head + 10., 66.),
                (w, 53.),
                (w, 76.),
            ],
            ink,
        );
        // Light, lantern and tapering tower.
        shape(c, &[(head, 17.), (w * 0.43, 5.), (w * 0.43, 33.)], sea);
        shape(
            c,
            &[
                (head - 5., 22.),
                (head + 5., 22.),
                (head + 10., 58.),
                (head - 10., 58.),
            ],
            ink,
        );
        shape(
            c,
            &[
                (head - 5., 30.),
                (head + 5., 30.),
                (head + 6., 38.),
                (head - 6., 38.),
            ],
            p.surface,
        );
        line(c, head, 51., head, 58., 4., p.surface);
        line(c, head - 8., 23., head + 8., 23., 3., ink);
        line(c, head - 5., 16., head - 5., 22., 2., ink);
        line(c, head + 5., 16., head + 5., 22., 2., ink);
        c.fill_circle(at(head, 18.), 3., p.accent_ink);
        shape(c, &[(head - 8., 15.), (head, 8.), (head + 8., 15.)], ink);
        // Wheelhouse and wake.
        line(c, boat - 35., 75., boat, 75., 2., p.surface);
        shape(
            c,
            &[
                (boat - 20., 66.),
                (boat + 22., 66.),
                (boat + 15., 73.),
                (boat - 16., 73.),
            ],
            ink,
        );
        line(c, boat - 10., 59., boat - 10., 54., 4., ink);
        line(c, boat - 11., 62., boat + 11., 62., 7., ink);
        for x in [-8., -2., 4., 10.] {
            c.fill_circle(at(boat + x, 62.), 1.5 * u, p.surface);
        }
        for (x, y) in [(boat + 6., 26.), (boat + 20., 19.), (w * 0.56, 39.)] {
            line(c, x - 5., y, x, y + 3., 1.5, ink);
            line(c, x, y + 3., x + 4., y - 1., 1.5, ink);
        }
        for (x, y, len) in [
            (boat, 81., 13.),
            (w * 0.48, 72., 18.),
            (w * 0.54, 79., 8.),
            (head - 12., 76., 23.),
            (head + 15., 81., 12.),
        ] {
            line(c, x, y, x + len, y, 1.5, coast);
        }
        c.pop_clip();
    }
}
