//! Characters, reactions and the widgets for working with models, used the way no example does:
//! long, foreign and hostile text, windows of any size, and hours of random events.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{image::ImageData, *};
use std::sync::Arc;

type Make = fn(&str) -> Box<dyn Widget>;

/// A sample behind a pointer.
struct Boxed(Box<dyn Widget>);
impl Widget for Boxed {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.0.wants_tick()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.0.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.0.handle_accessibility_action(id, action, ctx)
    }
}

fn picture() -> Arc<ImageData> {
    let pixels = [200, 120, 60, 255].repeat(24 * 16);
    Arc::new(ImageData::new(24, 16, pixels).expect("24 by 16 pixels"))
}

/// Every widget with `t` wherever it takes words.
const ALL: [(&str, Make); 19] = [
    ("Companion", |t| {
        let mut who = Companion::new(t).with_state(CompanionState::Waiting);
        who.set_status(Some(t));
        Box::new(who)
    }),
    ("CompanionBubble", |t| {
        let talk = CompanionBubble::new(Companion::new(t)).with_text(t);
        Box::new(talk.with_answers([t, "No"]))
    }),
    ("CompanionCrew", |t| {
        Box::new(CompanionCrew::new((0..5).map(|i| {
            CrewMember::new(format!("{i}"), t)
                .with_status(t)
                .with_state(CompanionState::ALL[i * 2])
        })))
    }),
    ("CompanionPeek", |t| {
        // The label of the field is the app's own.
        let field = TextBox::new().with_label("Message");
        Box::new(CompanionPeek::new(t, field))
    }),
    ("ReactionPicker", |_| {
        let picker = ReactionPicker::new(Reaction::ALL).with_names(true);
        Box::new(picker.with_count(Reaction::Cheer, u32::MAX, true))
    }),
    ("ReactionBurst", |t| {
        let mut burst = ReactionBurst::new(Notice::new("From Marlow", "Done."));
        burst.burst_from(t, Reaction::Love, Point::new(40., 20.), 3);
        Box::new(burst)
    }),
    ("Celebration", |t| {
        let done = Celebration::new(t).with_detail(t).with_agent(t);
        Box::new(done.with_action(t))
    }),
    ("MoodMeter", |t| {
        let reasons = [MoodReason::up(t), MoodReason::down(t)];
        let meter = MoodMeter::new(MoodScale::Load, 0.8).with_reasons(reasons);
        Box::new(meter.with_open(true))
    }),
    ("ResponseCompare", |t| {
        let answer = |id: &str, extra: &str| {
            ComparedAnswer::new(id, t)
                .with_text(format!("{t} {extra}"))
                .with_state(AnswerState::Done)
                .with_duration_ms(1_800)
                .with_cost(0.004)
        };
        let failed = answer("c", "").with_state(AnswerState::Failed(t.into()));
        let answers = vec![answer("a", "one"), answer("b", "two"), failed];
        Box::new(ResponseCompare::new(answers).with_prompt(t))
    }),
    ("TokenView", |t| {
        let tokens = (0..12).map(|i| {
            ScoredToken::new(format!("{t} "), i as f32 / 11.)
                .with_alternatives([(t, 0.3), ("other", 0.1)])
        });
        let view = TokenView::new(tokens.collect()).with_branching(true);
        Box::new(view.with_selected(1))
    }),
    ("PromptTemplate", |t| {
        let template = format!("{t} {{{{a}}}} {t} {{{{b}}}} {{{{c}}}}");
        let variable = |name: &str| PromptVariable::new(name).with_label(t).with_hint(t);
        let template = PromptTemplate::new(template)
            .with_title(t)
            .with_variable(variable("a").with_value(t))
            .with_variable(variable("b").with_choices([t, "two"]))
            .with_variable(variable("c").with_number(1, 9));
        Box::new(template)
    }),
    ("MemoryList", |t| {
        let entry = |id: &str| {
            MemoryEntry::new(id, t)
                .with_source(t)
                .with_age(t)
                .with_excerpt(t)
        };
        let list = MemoryList::new(vec![entry("a").with_pinned(true), entry("b"), entry("c")]);
        Box::new(list.with_title(t).with_open("b"))
    }),
    ("ImageGeneration", |t| {
        let image = ImageGeneration::new(t).with_details(t);
        Box::new(image.with_pictures(vec![picture(); 3]))
    }),
    ("EvalBoard", |t| {
        let case = |id: &str| {
            EvalCase::new(id, t)
                .with_group(t)
                .with_question(t)
                .with_output(0, t)
                .with_scores([
                    EvalScore::new(0.4)
                        .with_interval(0.3, 0.5)
                        .with_baseline(0.9),
                    EvalScore::running(),
                ])
        };
        let board = EvalBoard::new([t, "Atlas"]).with_title(t);
        Box::new(board.with_cases(vec![case("a"), case("b")]).with_open("a"))
    }),
    ("HandoffGraph", |t| {
        let agent = |id: &str| HandoffAgent::new(id, t).with_task(t);
        let agents = vec![agent("a"), agent("b"), agent("c")];
        let pass = Handoff::new("a", "b", t).with_state(HandoffState::Passing);
        let graph = HandoffGraph::new(agents, vec![pass, Handoff::new("b", "c", t)]);
        Box::new(graph.with_title(t).with_selected("b"))
    }),
    ("ComputerSteps", |t| {
        let steps = vec![
            ComputerStep::new(StepAction::Open(t.into())).with_image(picture()),
            ComputerStep::new(StepAction::Type(t.into())).with_note(t),
            ComputerStep::new(StepAction::Click(t.into()))
                .at(0.5, 0.5)
                .with_failed(t),
        ];
        Box::new(ComputerSteps::new(steps).with_title(t))
    }),
    ("RetrievalView", |t| {
        let passage = |id: &str| {
            Passage::new(id, t, t)
                .with_place(t)
                .with_reason(t)
                .with_score(0.8)
                .with_use(PassageUse::Used(1))
        };
        let view = RetrievalView::new(t, vec![passage("a"), passage("b")]);
        Box::new(view.with_open("a"))
    }),
    ("CostMeter", |t| {
        let meter = CostMeter::new(t, 75.)
            .with_days(vec![2., 5., 1., 9.], 30)
            .with_part(t, 28.)
            .with_part("Swift", 4.);
        Box::new(meter)
    }),
    ("ToolCatalog", |t| {
        let tool = |id: &str| CatalogTool::new(id, t, t).with_about(t);
        let tools = vec![
            tool("a").with_effect(ToolEffect::Destroys).with_locked(t),
            tool("b").with_changed(true),
        ];
        Box::new(ToolCatalog::new(tools).with_title(t))
    }),
];

fn texts() -> Vec<(&'static str, String)> {
    vec![
        ("empty", String::new()),
        ("one letter", "i".into()),
        (
            "sentence",
            "A longer sentence that says what the agent found, and where, and why it matters."
                .into(),
        ),
        (
            "word without a break",
            "Donaudampfschifffahrtsgesellschaft".repeat(4),
        ),
        (
            "Arabic",
            "مرحبا بالعالم، هذا نص طويل يكفي لملء السطر".into(),
        ),
        (
            "Hebrew with English",
            "שלום Rusty GUI עולם 42 בדיקה (test)".into(),
        ),
        (
            "Chinese",
            "你好，世界。这是一段没有空格的长文本。".repeat(3),
        ),
        ("emoji", "👩‍👩‍👧‍👦🏳️‍🌈 e\u{301}\u{302}\u{303} 👍🏽".into()),
        (
            "hostile",
            "\u{202e}evil\u{2066}\u{0}\u{1b}[31m\r\n\tnext\u{7f}\u{feff}\u{200b}line\u{2028}end"
                .into(),
        ),
        ("huge", "word ".repeat(4_000)),
    ]
}

fn host(make: Make, text: &str, theme: &Theme, width: u32, compact: bool) -> HeadlessHost<Boxed> {
    let mut h = HeadlessHost::new(Boxed(make(text)), theme.clone(), width, 200, 1., compact);
    fit(&mut h);
    h
}

/// Makes the window as tall as its content.
fn fit(h: &mut HeadlessHost<Boxed>) {
    h.layout();
    let room = Size::new(
        h.width as f32 - h.padding.left - h.padding.right,
        f32::INFINITY,
    );
    let height = {
        let ctx = h.context();
        h.widget.measure(Constraints::loose(room), &ctx).height
    };
    assert!(height.is_finite(), "height {height}");
    h.height = (height + h.padding.top + h.padding.bottom).ceil().max(1.) as u32;
    h.layout();
}

fn walk<'a>(n: &'a LayoutNode, f: &mut impl FnMut(&'a LayoutNode)) {
    f(n);
    for c in &n.children {
        walk(c, f);
    }
}

fn nodes(n: &AccessibilityNode, f: &mut impl FnMut(&AccessibilityNode)) {
    f(n);
    for c in &n.children {
        nodes(c, f);
    }
}

fn still() -> Theme {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    theme
}

fn each(job: impl Fn(&str, Make) + Sync) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some((name, make)) =
                    ALL.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    job(name, *make);
                }
            });
        }
    });
}

#[test]
fn any_text_fits_and_is_safe_to_read_out() {
    let theme = Theme::default_light();
    each(|name, make| {
        for (kind, text) in texts() {
            for (width, compact) in [(240, false), (320, true), (720, false)] {
                let mut h = host(make, &text, &theme, width, compact);
                let findings = h.audit();
                if let Some(first) = findings.first() {
                    panic!(
                        "{name}, {kind} at {width}: {} findings, {first:#?}",
                        findings.len()
                    );
                }
                assert!(h.height < 60_000, "{name}, {kind}: {} tall", h.height);
                walk(&h.layout(), &mut |n| {
                    let Some(s) = &n.semantics else { return };
                    let value = s.value.as_ref().map(AccessValue::display);
                    for words in [&s.name, &s.description, &value].into_iter().flatten() {
                        // Line breaks may stay in long text.
                        let bad = words.chars().find(|c| {
                            (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                        });
                        assert!(bad.is_none(), "{name}, {kind}: {bad:?} in {words:?}");
                    }
                });
                h.render();
            }
        }
    });
}

#[test]
fn the_picture_is_the_same_through_the_scene_and_needs_no_pixels_back() {
    let theme = Theme::default_dark();
    each(|name, make| {
        for scale in [1., 1.5, 2.] {
            let mut h = host(make, "Harbor survey", &theme, 420, false);
            h.scale_factor = scale;
            assert_eq!(h.pixel_reading_call(), None, "{name} would leave the GPU");
            let direct = h.render();
            assert!(
                direct.data == h.render_via_scene().data,
                "{name} at {scale}"
            );
        }
    });
}

/// Whether a line appears along every side of `r` when the widget has the keyboard, which is
/// what a person sees of the focus.
fn framed(on: &Pixmap, off: &Pixmap, r: &Rect) -> bool {
    let wide = on.width as i32;
    let changed = |x: i32, y: i32| {
        let inside = (0..wide).contains(&x) && (0..on.height as i32).contains(&y);
        let i = (y * wide + x) as usize * 4;
        inside && on.data[i..i + 4] != off.data[i..i + 4]
    };
    let (x0, y0) = (r.x.round() as i32, r.y.round() as i32);
    let (x1, y1) = (r.right().round() as i32, r.bottom().round() as i32);
    // Rings stand a little outside, field borders on the edge, and corners are round.
    let side = |from: i32, to: i32, at: &dyn Fn(i32, i32) -> bool| {
        let seen = (from..to).filter(|&k| (-6..=4).any(|d| at(k, d))).count();
        seen * 2 >= (to - from).max(1) as usize
    };
    side(x0, x1, &|x, d| changed(x, y0 + d))
        && side(x0, x1, &|x, d| changed(x, y1 - 1 - d))
        && side(y0, y1, &|y, d| changed(x0 + d, y))
        && side(y0, y1, &|y, d| changed(x1 - 1 - d, y))
}

#[test]
fn a_ring_reaches_every_control_without_a_pointer() {
    each(|name, make| {
        for compact in [false, true] {
            let mut h = host(make, "Harbor survey", &still(), 720, compact);
            h.scale_factor = 1.;
            let mut left = Vec::new();
            nodes(&h.accessibility_tree().root, &mut |n| {
                if n.interactive && !n.children.iter().any(|c| c.interactive) {
                    left.push((n.label.clone(), n.bounds));
                }
            });
            let keys = [
                Key::Tab,
                Key::Tab,
                Key::ArrowRight,
                Key::ArrowRight,
                Key::ArrowDown,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowUp,
                Key::Home,
                Key::End,
            ];
            let mut dice = Dice(7);
            for step in 0..500 {
                // Tab leaves at the end; come in again at the front.
                if h.focused.is_none() {
                    h.focused = Some(h.widget.id());
                }
                h.dispatch(&Event::KeyDown {
                    // Once through with Tab and with the arrows, then anywhere.
                    key: match step {
                        0..60 => Key::Tab,
                        60 => Key::Home,
                        61..80 => Key::ArrowRight,
                        80..100 => Key::ArrowDown,
                        _ => keys[dice.roll(keys.len())],
                    },
                    modifiers: Modifiers::default(),
                    keypad: false,
                });
                if h.focused.is_none() {
                    continue;
                }
                let on = h.render();
                let focused = h.focused.take();
                let off = h.render();
                h.focused = focused;
                left.retain(|(_, r)| !framed(&on, &off, r));
                if left.is_empty() {
                    break;
                }
            }
            assert!(
                left.is_empty(),
                "{name} compact {compact}: no ring on {left:?}"
            );
        }
    });
}

/// A small generator, so a failure repeats.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % sides
    }
}

#[test]
fn random_events_leave_every_widget_sound_and_at_rest() {
    each(|name, make| {
        for seed in 1..=6_u64 {
            let compact = seed % 2 == 0;
            let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let mut h = host(make, "Harbor survey", &Theme::default_dark(), 420, compact);
            for _ in 0..500 {
                let pos = Point::new(
                    dice.roll(460) as f32 - 20.,
                    dice.roll(h.height as usize + 40) as f32 - 20.,
                );
                let modifiers = Modifiers {
                    shift: dice.roll(6) == 0,
                    ..Modifiers::default()
                };
                let button = MouseButton::Left;
                let event = match dice.roll(12) {
                    0 | 1 => Event::PointerMove(pos),
                    2 | 3 => {
                        h.dispatch(&Event::PointerMove(pos));
                        Event::PointerDown {
                            pos,
                            button,
                            modifiers,
                        }
                    }
                    4 | 5 => Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    },
                    6 => Event::TextInput(["a", "7", " ", "é", "漢"][dice.roll(5)].into()),
                    7 | 8 => Event::Tick {
                        dt_ms: [0., 16., 200., 9_000.][dice.roll(4)],
                    },
                    _ => Event::KeyDown {
                        key: [
                            Key::Tab,
                            Key::Enter,
                            Key::Character(' '),
                            Key::ArrowDown,
                            Key::ArrowUp,
                            Key::ArrowLeft,
                            Key::ArrowRight,
                            Key::Escape,
                            Key::Home,
                            Key::End,
                            Key::Backspace,
                        ][dice.roll(11)],
                        modifiers,
                        keypad: false,
                    },
                };
                h.dispatch(&event);
                if dice.roll(8) == 0 {
                    let mut targets = Vec::new();
                    walk(&h.layout(), &mut |n| {
                        targets.extend(n.interactive.then_some(n.id));
                    });
                    if !targets.is_empty() {
                        let target = targets[dice.roll(targets.len())];
                        let action = [
                            AccessAction::Press,
                            AccessAction::Focus,
                            AccessAction::Increment,
                            AccessAction::Decrement,
                            AccessAction::Expand,
                            AccessAction::Collapse,
                            AccessAction::SetValueText("Hi".into()),
                            AccessAction::SetValueNumber(f64::NAN),
                        ][dice.roll(8)]
                        .clone();
                        h.perform_accessibility_action(target, &action);
                    }
                }
                if dice.roll(10) == 0 {
                    fit(&mut h);
                }
            }
            fit(&mut h);
            let findings = h.audit();
            assert!(findings.is_empty(), "{name}, seed {seed}: {findings:#?}");
            h.render();
            // Reduced motion from here on: whatever was moving ends at once.
            h.theme = still();
            for _ in 0..3 {
                h.dispatch(&Event::Tick { dt_ms: 16. });
            }
            h.dispatch(&Event::Tick { dt_ms: 60_000. });
            h.focused = None;
            // What plays a few steps by itself shows one for each long frame.
            for _ in 0..4 {
                h.dispatch(&Event::Tick { dt_ms: 60_000. });
            }
            h.layout();
            assert!(!h.widget.wants_tick(), "{name}, seed {seed} never rests");
        }
    });
}
