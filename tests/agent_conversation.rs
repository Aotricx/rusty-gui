//! Behavior, accessibility and geometry probes for the conversation components.
#![allow(clippy::expect_used, clippy::unwrap_used)]
use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::widgets::agent::*;
use rusty_gui::*;
use std::{cell::RefCell, rc::Rc};

fn key(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}
fn press(p: Point) -> Event {
    Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn release(p: Point) -> Event {
    Event::PointerUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn click<W: Widget>(w: &mut W, p: Point, c: &UiContext<'_>) {
    w.handle_event(&press(p), c);
    w.handle_event(&release(p), c);
}
/// Runs `f` for Dark/Light x Desktop/Compact.
fn matrix(mut f: impl FnMut(&UiContext<'_>)) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            f(&UiContext {
                theme: &theme,
                compact,
                scale_factor: 2.,
                focused: None,
                focus_visible: true,
            });
        }
    }
}
fn focused<'a>(c: &UiContext<'a>, id: WidgetId) -> UiContext<'a> {
    UiContext {
        focused: Some(id),
        ..*c
    }
}
fn find<'a>(n: &'a LayoutNode, label: &str) -> Option<&'a LayoutNode> {
    if n.label == label {
        return Some(n);
    }
    n.children.iter().find_map(|c| find(c, label))
}
fn clean(n: &LayoutNode, v: Rect, c: &UiContext<'_>) {
    let f = audit_tree(n, v, c.compact);
    assert!(f.is_empty(), "compact={} {f:#?}", c.compact);
}
fn sem(n: &LayoutNode) -> &Semantics {
    n.semantics.as_ref().expect("semantics")
}

// ---------------------------------------------------------------- MessageActions

#[test]
fn message_actions_toggle_exclusive_rating_and_copy() {
    matrix(|c| {
        let mem = MemoryClipboard::new();
        let mut w = MessageActions::standard()
            .with_copy_text("hello")
            .with_clipboard(mem.clone());
        let v = Rect::new(0., 0., 480., 200.);
        w.set_viewport(v);
        w.set_revealed(true);
        let r = Rect::new(24., 100., 400., c.control_height());
        let n = w.layout(r, c);
        clean(&n, v, c);
        let like = find(&n, "Good response").expect("like").bounds;
        let dislike = find(&n, "Bad response").expect("dislike").bounds;
        click(&mut w, like.center(), c);
        assert_eq!(w.rating(), Some(Rating::Positive));
        assert_eq!(
            w.take_event(),
            Some(MessageActionEvent::Rate(Some(Rating::Positive)))
        );
        click(&mut w, dislike.center(), c);
        assert_eq!(w.rating(), Some(Rating::Negative));
        w.take_event();
        click(&mut w, dislike.center(), c);
        assert_eq!(w.rating(), None);
        let n = w.layout(r, c);
        let copy = find(&n, "Copy message").expect("copy").bounds;
        click(&mut w, copy.center(), c);
        assert_eq!(w.take_event(), Some(MessageActionEvent::Rate(None)));
        assert_eq!(w.take_event(), Some(MessageActionEvent::Copy));
        let mut clip = mem;
        let _ = clip.read_text();
    });
}

#[test]
fn message_actions_hidden_on_desktop_until_revealed_always_on_compact() {
    matrix(|c| {
        let mut w = MessageActions::standard();
        let r = Rect::new(24., 24., 400., c.control_height());
        let n = w.layout(r, c);
        let copy = find(&n, "Copy message").expect("copy");
        assert_eq!(copy.interactive, c.compact);
        w.set_revealed(true);
        let n = w.layout(r, c);
        assert!(find(&n, "Copy message").expect("copy").interactive);
    });
}

#[test]
fn message_actions_keyboard_roving_and_shortcut_tooltips() {
    matrix(|c| {
        let mut w = MessageActions::standard()
            .with_copy_text("x")
            .with_clipboard(MemoryClipboard::new());
        let r = Rect::new(24., 24., 400., c.control_height());
        let fc = focused(c, w.id());
        let n = w.layout(r, &fc);
        // Focus reveals the toolbar.
        assert!(find(&n, "Copy message").expect("copy").interactive);
        assert!(
            sem(find(&n, "Copy message").expect("copy"))
                .shortcut
                .is_some()
        );
        w.handle_event(&key(Key::ArrowRight), &fc);
        w.handle_event(&key(Key::Enter), &fc);
        assert_eq!(w.take_event(), Some(MessageActionEvent::Regenerate));
        w.handle_event(&key(Key::End), &fc);
        w.handle_event(&key(Key::Enter), &fc);
        assert_eq!(
            w.take_event(),
            Some(MessageActionEvent::Rate(Some(Rating::Negative)))
        );
        // Tab leaves after the last button.
        assert!(!w.handle_event(&key(Key::Tab), &fc).handled);
    });
}

#[test]
fn message_actions_branches_and_reactions_picker() {
    matrix(|c| {
        let mut w = MessageActions::new([MessageAction::Copy, MessageAction::React])
            .with_branches(2, 3)
            .with_reactions(["Helpful", "Clear", "Funny"]);
        let v = Rect::new(0., 0., 520., 300.);
        w.set_viewport(v);
        w.set_revealed(true);
        let r = Rect::new(24., 160., 400., c.control_height());
        let n = w.layout(r, c);
        clean(&n, v, c);
        assert!(find(&n, "2/3").is_some());
        click(
            &mut w,
            find(&n, "Next version").expect("next").bounds.center(),
            c,
        );
        assert_eq!(w.take_event(), Some(MessageActionEvent::NextBranch));
        click(
            &mut w,
            find(&n, "Previous version").expect("prev").bounds.center(),
            c,
        );
        assert_eq!(w.take_event(), Some(MessageActionEvent::PreviousBranch));
        click(
            &mut w,
            find(&n, "Add reaction").expect("react").bounds.center(),
            c,
        );
        assert!(w.is_picker_open());
        let n = w.layout(r, c);
        clean(&n, v, c);
        let clear = find(&n, "Clear").expect("chip").bounds;
        click(&mut w, clear.center(), c);
        assert_eq!(w.reaction(), Some(1));
        assert_eq!(w.take_event(), Some(MessageActionEvent::React(1)));
        assert!(!w.is_picker_open());
        // Escape dismisses the picker only.
        let n = w.layout(r, c);
        let react = find(&n, "Add reaction").expect("react").bounds.center();
        click(&mut w, react, c);
        assert!(w.is_picker_open());
        w.handle_event(&key(Key::Escape), &focused(c, w.id()));
        assert!(!w.is_picker_open());
    });
}

// ---------------------------------------------------------------- StreamingText / Message

#[test]
fn streaming_text_announces_only_on_completion() {
    matrix(|c| {
        let mut s = StreamingText::streaming();
        let v = Rect::new(0., 0., 480., 400.);
        for tok in ["Hello", ", ", "**wor", "ld**"] {
            s.push(tok);
        }
        assert!(s.is_streaming());
        let h = s.fit(400., c);
        let n = s.layout(Rect::new(24., 24., 400., h), c);
        clean(&n, v, c);
        let live = sem(&n);
        assert_eq!(live.live, LivePoliteness::Polite);
        assert_eq!(live.role, Some(AccessRole::Status));
        assert_eq!(live.value, Some(AccessValue::Text(String::new())));
        s.finish();
        let h2 = s.fit(400., c);
        assert!(h2 < h, "caret line is released when streaming ends");
        let n = s.layout(Rect::new(24., 24., 400., h2), c);
        assert_eq!(
            sem(&n).value,
            Some(AccessValue::Text("Hello, **world**".into()))
        );
        assert_eq!(s.text(), "Hello, **world**");
    });
}

#[test]
fn streaming_text_grows_with_appended_tokens() {
    matrix(|c| {
        let mut s = StreamingText::streaming();
        s.push("one ");
        let a = s.fit(240., c);
        for _ in 0..40 {
            s.push("word ");
        }
        assert!(s.fit(240., c) > a);
    });
}

fn sample_messages() -> Vec<Message> {
    vec![
        Message::user("Can you summarize the design notes?")
            .with_author("Ada Lovelace")
            .with_timestamp("10:42")
            .with_attachments(["notes.md", "diagram.png", "budget-2026.csv", "extra.txt"]),
        Message::assistant("Sure — here is a **summary**:\n\n- tokens only\n- calm motion\n\n```rust\nlet x = 1;\n```")
            .with_author("Assistant")
            .with_timestamp("10:43")
            .with_avatar(Avatar::new("Assistant"))
            .with_actions(MessageActions::standard().with_branches(1, 2)),
        Message::system("Conversation exported to example.com"),
        Message::error("The request timed out. Try again in a moment."),
    ]
}

#[test]
fn message_variants_pass_probe_in_all_modes() {
    matrix(|c| {
        for mut m in sample_messages() {
            let v = Rect::new(0., 0., 520., 800.);
            let w = 480.;
            let h = m.fit(w, c);
            assert!(h > 0.);
            let n = m.layout(Rect::new(20., 20., w, h), c);
            clean(&n, v, c);
            assert!(n.bounds.height >= h - 0.5);
        }
    });
}

#[test]
fn message_roles_and_accessibility() {
    matrix(|c| {
        let mut ms = sample_messages();
        let names: Vec<_> = ms
            .iter_mut()
            .map(|m| {
                let h = m.fit(480., c);
                m.layout(Rect::new(0., 0., 480., h), c).label
            })
            .collect();
        assert_eq!(
            names,
            [
                "User message",
                "Assistant message",
                "System message",
                "Error message"
            ]
        );
        let h = ms[3].fit(480., c);
        let n = ms[3].layout(Rect::new(0., 0., 480., h), c);
        assert_eq!(sem(&n).role, Some(AccessRole::Alert));
    });
}

#[test]
fn message_actions_reveal_on_hover_and_events_surface() {
    matrix(|c| {
        let mut m = Message::assistant("Hello there")
            .with_actions(MessageActions::standard().with_clipboard(MemoryClipboard::new()));
        let w = 480.;
        let h = m.fit(w, c);
        let r = Rect::new(20., 20., w, h);
        let n = m.layout(r, c);
        let copy = find(&n, "Copy message").expect("copy");
        assert_eq!(copy.interactive, c.compact);
        m.handle_event(&Event::PointerMove(r.center()), c);
        let n = m.layout(r, c);
        let like = find(&n, "Good response").expect("like");
        assert!(like.interactive);
        click(&mut m, like.bounds.center(), c);
        assert_eq!(
            m.take_action(),
            Some(MessageActionEvent::Rate(Some(Rating::Positive)))
        );
    });
}

#[test]
fn message_streaming_helpers() {
    matrix(|c| {
        let mut m = Message::assistant_streaming();
        assert!(m.is_streaming());
        m.push_token("Hi ");
        m.push_token("there");
        m.finish_stream();
        assert!(!m.is_streaming());
        assert_eq!(m.text(), "Hi there");
        let h = m.fit(300., c);
        assert!(h > 0.);
    });
}

// ---------------------------------------------------------------- Conversation

fn long_conversation(n: usize) -> Conversation {
    let mut c = Conversation::new();
    for i in 0..n {
        if i % 2 == 0 {
            c.push(Message::user(format!("Question number {i} about layout")));
        } else {
            c.push(
                Message::assistant(format!("Answer {i}: tokens only, calm motion.")).with_actions(
                    MessageActions::standard().with_clipboard(MemoryClipboard::new()),
                ),
            );
        }
    }
    c
}

#[test]
fn conversation_virtualizes_and_sticks_to_bottom() {
    matrix(|c| {
        let mut conv = long_conversation(2000);
        let v = Rect::new(0., 0., 560., 480.);
        let r = Rect::new(0., 0., 560., 480.);
        let n = conv.layout(r, c);
        clean(&n, v, c);
        assert!(conv.is_stuck());
        assert!(
            conv.materialized() < 20,
            "materialized {}",
            conv.materialized()
        );
        assert!(conv.visible_indices().end == 2000);
        assert!((conv.scroll_offset() - conv.max_offset()).abs() < 1.);
    });
}

#[test]
fn conversation_detaches_on_scroll_up_and_jump_button_restores() {
    matrix(|c| {
        let mut conv = long_conversation(40);
        let v = Rect::new(0., 0., 560., 480.);
        let r = v;
        conv.layout(r, c);
        assert!(!conv.is_jump_visible());
        let fc = focused(c, conv.id());
        conv.handle_event(
            &Event::Scroll {
                pos: r.center(),
                delta_x: 0.,
                delta_y: -300.,
                modifiers: Modifiers::default(),
            },
            &fc,
        );
        assert!(!conv.is_stuck());
        // Settle on the measured heights of the messages the scroll brought in.
        conv.layout(r, c);
        // A message arriving while detached does not move the view.
        let before = conv.scroll_offset();
        conv.push(Message::user("new"));
        let n = conv.layout(r, c);
        clean(&n, v, c);
        assert!((conv.scroll_offset() - before).abs() < 0.5);
        assert!(conv.is_jump_visible());
        let jump = find(&n, "Jump to latest").expect("jump");
        assert_eq!(sem(jump).role, Some(AccessRole::Button));
        assert!(jump.bounds.height >= if c.compact { 44. } else { 24. });
        click(&mut conv, jump.bounds.center(), c);
        assert!(conv.is_stuck());
        conv.layout(r, c);
        assert!(!conv.is_jump_visible());
        assert!((conv.scroll_offset() - conv.max_offset()).abs() < 1.);
    });
}

#[test]
fn conversation_follows_streaming_message() {
    matrix(|c| {
        let mut conv = long_conversation(6);
        let i = conv.push(Message::assistant_streaming());
        let v = Rect::new(0., 0., 560., 320.);
        conv.layout(v, c);
        let mut last = conv.max_offset();
        for k in 0..60 {
            if let Some(m) = conv.message_mut(i) {
                m.push_token(&format!("token{k} "));
            }
            conv.layout(v, c);
        }
        assert!(conv.max_offset() > last);
        assert!((conv.scroll_offset() - conv.max_offset()).abs() < 1.);
        last = conv.max_offset();
        if let Some(m) = conv.message_mut(i) {
            m.finish_stream();
        }
        conv.layout(v, c);
        assert!(conv.max_offset() <= last);
    });
}

#[test]
fn conversation_keyboard_scrolls_and_tabs_through_message_actions() {
    matrix(|c| {
        let mut conv = long_conversation(12);
        let v = Rect::new(0., 0., 560., 400.);
        conv.layout(v, c);
        let fc = focused(c, conv.id());
        conv.handle_event(&key(Key::PageUp), &fc);
        assert!(!conv.is_stuck());
        conv.handle_event(&key(Key::End), &fc);
        assert!(conv.is_stuck());
        conv.handle_event(&key(Key::Tab), &fc);
        let n = conv.layout(v, &fc);
        clean(&n, v, c);
        // Focus entered the first message with actions, which are revealed by focus alone.
        let idx = conv.visible_indices();
        assert!(idx.contains(&1) || idx.contains(&11));
        conv.handle_event(&key(Key::Home), &fc);
    });
}

#[test]
fn conversation_empty_state_and_accessibility() {
    matrix(|c| {
        let mut conv =
            Conversation::new().with_empty_state("Ask anything", "Messages appear here.");
        let v = Rect::new(0., 0., 480., 320.);
        let n = conv.layout(v, c);
        clean(&n, v, c);
        assert_eq!(sem(&n).role, Some(AccessRole::ScrollArea));
        assert!(find(&n, "Ask anything").is_some());
        assert!(conv.is_empty());
    });
}

#[test]
fn conversation_a11y_press_on_jump() {
    matrix(|c| {
        let mut conv = long_conversation(40);
        let v = Rect::new(0., 0., 560., 480.);
        conv.layout(v, c);
        conv.handle_event(&key(Key::Home), &focused(c, conv.id()));
        let n = conv.layout(v, c);
        let jump = find(&n, "Jump to latest").expect("jump").id;
        conv.handle_accessibility_action(jump, &AccessAction::Press, c);
        assert!(conv.is_stuck());
    });
}

// ---------------------------------------------------------------- PromptInput

fn composer() -> PromptInput {
    PromptInput::new()
        .with_clipboard(MemoryClipboard::new())
        .with_limit(40)
}
fn type_text(w: &mut PromptInput, text: &str, c: &UiContext<'_>) {
    w.handle_event(&Event::TextInput(text.into()), c);
}

#[test]
fn prompt_enter_submits_shift_enter_newlines() {
    matrix(|c| {
        let mut w = composer();
        let v = Rect::new(0., 0., 560., 400.);
        let h = w.fit(520., c);
        let fc = focused(c, w.id());
        let n = w.layout(Rect::new(20., 20., 520., h), &fc);
        clean(&n, v, c);
        type_text(&mut w, "hello", &fc);
        w.handle_event(
            &Event::KeyDown {
                keypad: false,
                key: Key::Enter,
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
            },
            &fc,
        );
        type_text(&mut w, "world", &fc);
        assert_eq!(w.value(), "hello\nworld");
        assert!(w.take_submitted().is_none());
        w.handle_event(&key(Key::Enter), &fc);
        let sub = w.take_submitted().expect("submitted");
        assert_eq!(sub.text, "hello\nworld");
        assert_eq!(w.value(), "");
        // Empty drafts never submit.
        w.handle_event(&key(Key::Enter), &fc);
        assert!(w.take_submitted().is_none());
    });
}

#[test]
fn prompt_enter_during_ime_composition_does_not_submit() {
    matrix(|c| {
        let mut w = composer();
        let h = w.fit(520., c);
        let fc = focused(c, w.id());
        w.layout(Rect::new(20., 20., 520., h), &fc);
        w.handle_event(&Event::Ime(ImeEvent::Start), &fc);
        w.handle_event(
            &Event::Ime(ImeEvent::Preedit {
                text: "にほん".into(),
                selection: None,
                replacement: None,
            }),
            &fc,
        );
        w.handle_event(&key(Key::Enter), &fc);
        assert!(w.take_submitted().is_none());
    });
}

#[test]
fn prompt_auto_grows_to_max_then_scrolls() {
    matrix(|c| {
        let mut w = composer().with_max_lines(4);
        let w0 = 520.;
        let h0 = w.fit(w0, c);
        let fc = focused(c, w.id());
        w.layout(Rect::new(20., 20., w0, h0), &fc);
        for _ in 0..3 {
            w.handle_event(&Event::TextInput("line".into()), &fc);
            w.handle_event(
                &Event::KeyDown {
                    keypad: false,
                    key: Key::Enter,
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::default()
                    },
                },
                &fc,
            );
        }
        w.layout(Rect::new(20., 20., w0, h0), &fc);
        let h3 = w.fit(w0, c);
        assert!(h3 > h0, "{h3} > {h0}");
        for _ in 0..30 {
            w.handle_event(&Event::TextInput("x".into()), &fc);
            w.handle_event(
                &Event::KeyDown {
                    keypad: false,
                    key: Key::Enter,
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::default()
                    },
                },
                &fc,
            );
        }
        w.layout(Rect::new(20., 20., w0, h3), &fc);
        let hmax = w.fit(w0, c);
        assert!(hmax < h0 + 6. * 24. + 80., "capped: {hmax}");
        w.layout(Rect::new(20., 20., w0, hmax), &fc);
        let hmax2 = w.fit(w0, c);
        assert!((hmax - hmax2).abs() < 0.5);
    });
}

#[test]
fn prompt_send_becomes_stop_and_attachments_are_removable() {
    matrix(|c| {
        let mut w = composer().with_attachments(["notes.md", "diagram.png"]);
        let v = Rect::new(0., 0., 560., 400.);
        let h = w.fit(520., c);
        let r = Rect::new(20., 20., 520., h);
        let n = w.layout(r, c);
        clean(&n, v, c);
        let send = find(&n, "Send message").expect("send");
        assert!(!send.interactive, "disabled while empty");
        let fc = focused(c, w.id());
        type_text(&mut w, "go", &fc);
        let n = w.layout(r, c);
        let send = find(&n, "Send message").expect("send").bounds;
        click(&mut w, send.center(), c);
        let sub = w.take_submitted().expect("submit by click");
        assert_eq!(sub.attachments, ["notes.md", "diagram.png"]);
        assert!(w.attachments().is_empty());
        // Generating: Stop.
        w.set_generating(true);
        let h = w.fit(520., c);
        let n = w.layout(Rect::new(20., 20., 520., h), c);
        let stop = find(&n, "Stop generating").expect("stop");
        assert!(stop.interactive);
        let center = stop.bounds.center();
        click(&mut w, center, c);
        assert!(w.take_stop_requested());
        // Remove chip.
        let mut w = composer().with_attachments(["a.txt"]);
        let h = w.fit(520., c);
        let n = w.layout(Rect::new(20., 20., 520., h), c);
        let rm = find(&n, "Remove a.txt").expect("remove").bounds.center();
        click(&mut w, rm, c);
        assert!(w.attachments().is_empty());
    });
}

#[test]
fn prompt_counter_limit_and_disabled() {
    matrix(|c| {
        let mut w = composer();
        let h = w.fit(520., c);
        let r = Rect::new(20., 20., 520., h);
        let fc = focused(c, w.id());
        w.layout(r, &fc);
        type_text(&mut w, &"a".repeat(45), &fc);
        assert!(w.is_over_limit());
        w.handle_event(&key(Key::Enter), &fc);
        assert!(w.take_submitted().is_none(), "over limit never submits");
        let n = w.layout(r, &fc);
        assert!(find(&n, "45 / 40").is_some());
        clean(&n, Rect::new(0., 0., 560., 400.), c);
        let mut w = composer().with_value("hi").with_disabled(true);
        let h = w.fit(520., c);
        let n = w.layout(Rect::new(20., 20., 520., h), c);
        clean(&n, Rect::new(0., 0., 560., 400.), c);
        assert!(!find(&n, "Send message").expect("send").interactive);
        w.handle_event(&key(Key::Enter), &focused(c, w.id()));
        assert!(w.take_submitted().is_none());
    });
}

#[test]
fn prompt_tab_order_and_slots() {
    matrix(|c| {
        let mut w = composer()
            .with_attachments(["a.txt"])
            .with_tool(Button::new("Search"));
        let h = w.fit(520., c);
        let fc = focused(c, w.id());
        let n = w.layout(Rect::new(20., 20., 520., h), &fc);
        clean(&n, Rect::new(0., 0., 560., 400.), c);
        // Editor -> remove -> tool -> send, then leave.
        for _ in 0..3 {
            assert!(w.handle_event(&key(Key::Tab), &fc).handled);
        }
        let shift = Event::KeyDown {
            keypad: false,
            key: Key::Tab,
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        };
        assert!(w.handle_event(&shift, &fc).handled);
        assert!(w.handle_event(&key(Key::Tab), &fc).handled);
        assert!(!w.handle_event(&key(Key::Tab), &fc).handled);
    });
}

// ---------------------------------------------------------------- Suggestions

#[test]
fn suggestions_scroll_rove_and_select() {
    matrix(|c| {
        let mut w = Suggestions::new([
            "Summarize this document",
            "Explain the error",
            "Write a unit test",
            "Draft a release note",
            "Translate to French",
            "Plan the migration",
        ]);
        let v = Rect::new(0., 0., 420., 120.);
        let r = Rect::new(20., 20., 380., c.control_height());
        let n = w.layout(r, c);
        clean(&n, v, c);
        let first = find(&n, "Summarize this document").expect("chip").bounds;
        // Pointer selection.
        click(&mut w, first.center(), c);
        assert_eq!(
            w.take_selected().as_deref(),
            Some("Summarize this document")
        );
        // Keyboard roving scrolls the clipped chip into view; Tab leaves.
        let fc = focused(c, w.id());
        for _ in 0..5 {
            w.handle_event(&key(Key::ArrowRight), &fc);
        }
        assert_eq!(w.active(), Some(5));
        assert!(w.scroll_offset() > 0.);
        let n = w.layout(r, &fc);
        clean(&n, v, c);
        w.handle_event(&key(Key::Enter), &fc);
        assert_eq!(w.take_selected().as_deref(), Some("Plan the migration"));
        assert!(!w.handle_event(&key(Key::Tab), &fc).handled);
        // Wheel scrolls horizontally.
        w.handle_event(&key(Key::Home), &fc);
        w.layout(r, &fc);
        let before = w.scroll_offset();
        w.handle_event(
            &Event::Scroll {
                pos: r.center(),
                delta_x: 0.,
                delta_y: 60.,
                modifiers: Modifiers::default(),
            },
            &fc,
        );
        assert!(w.scroll_offset() > before);
    });
}

// ---------------------------------------------------------------- ReasoningEffort

#[test]
fn reasoning_effort_selects_with_keyboard_and_describes() {
    matrix(|c| {
        let mut w = ReasoningEffort::standard();
        let v = Rect::new(0., 0., 480., 160.);
        let size = w.measure(Constraints::loose(Size::new(440., 200.)), c);
        let fc = focused(c, w.id());
        let r = Rect::new(20., 20., 440., size.height);
        let n = w.layout(r, &fc);
        clean(&n, v, c);
        assert_eq!(w.selected(), Some("medium"));
        assert!(find(&n, "Balanced speed and depth").is_some());
        w.handle_event(&key(Key::ArrowRight), &fc);
        assert_eq!(w.selected(), Some("high"));
        assert!(w.take_changed());
        let n = w.layout(r, &fc);
        assert!(find(&n, "Slowest, most thorough reasoning").is_some());
        let low = find(&n, "Low").expect("low").bounds.center();
        click(&mut w, low, c);
        assert_eq!(w.selected(), Some("low"));
        assert_eq!(sem(&n).role, Some(AccessRole::Group));
    });
}

// ---------------------------------------------------------------- ContextUsage

#[test]
fn context_usage_levels_are_labelled_not_color_only() {
    matrix(|c| {
        let v = Rect::new(0., 0., 520., 360.);
        for (used, level, badge) in [
            (12_400, UsageLevel::Normal, false),
            (160_000, UsageLevel::Warning, true),
            (190_000, UsageLevel::Critical, true),
        ] {
            let mut w = ContextUsage::new(used, 200_000);
            assert_eq!(w.level(), level);
            let size = w.measure(Constraints::loose(Size::new(400., 100.)), c);
            let r = Rect::new(24., 280., size.width, size.height);
            let n = w.layout(r, c);
            clean(&n, v, c);
            let desc = sem(&n).description.clone().unwrap_or_default();
            assert_eq!(
                desc.contains("Warning") || desc.contains("Critical"),
                badge,
                "{desc}"
            );
        }
    });
}

#[test]
fn context_usage_card_on_hover_focus_and_click() {
    matrix(|c| {
        let mut w = ContextUsage::new(160_000, 200_000).with_breakdown([
            ("System prompt", 2_000),
            ("Messages", 140_000),
            ("Tools", 18_000),
        ]);
        let v = Rect::new(0., 0., 520., 400.);
        w.set_viewport(v);
        let size = w.measure(Constraints::loose(Size::new(400., 100.)), c);
        let r = Rect::new(24., 300., size.width, size.height);
        w.layout(r, c);
        w.handle_event(&Event::PointerMove(r.center()), c);
        assert_eq!(w.is_card_open(), !c.compact, "hover card is desktop only");
        w.handle_event(&Event::PointerMove(Point::new(500., 20.)), c);
        assert!(!w.is_card_open());
        // Keyboard focus-visible opens it on desktop; Enter pins it everywhere.
        let fc = focused(c, w.id());
        w.layout(r, &fc);
        w.handle_event(&key(Key::Enter), &fc);
        let n = w.layout(r, &fc);
        assert!(w.is_card_open());
        clean(&n, v, c);
        assert!(find(&n, "Messages 140k").is_some());
        w.handle_event(&key(Key::Escape), &fc);
        w.layout(r, c);
        assert!(!w.is_card_open());
    });
}

// ---------------------------------------------------------------- Citations & Sources

fn cites() -> Vec<Citation> {
    vec![
        Citation::new(
            "Design tokens explained",
            "https://www.example.com/docs/tokens",
            "Tokens are named design decisions shared across surfaces and states.",
        ),
        Citation::new(
            "Accessible hit targets",
            "https://example.org/a11y/targets",
            "Interactive targets should be at least 24 CSS pixels.",
        ),
        Citation::new(
            "Motion guidelines",
            "https://example.net/motion",
            "Keep transitions under 240ms.",
        ),
    ]
}

#[test]
fn inline_citation_card_activation_and_a11y() {
    matrix(|c| {
        let mut w = InlineCitation::new(1, cites().remove(0));
        let v = Rect::new(0., 0., 480., 320.);
        w.set_viewport(v);
        let size = w.measure(Constraints::loose(Size::new(200., 100.)), c);
        let r = Rect::new(40., 200., size.width, size.height);
        let n = w.layout(r, c);
        clean(&n, v, c);
        assert_eq!(sem(&n).role, Some(AccessRole::Link));
        assert!(
            sem(&n)
                .name
                .as_deref()
                .unwrap_or("")
                .contains("Design tokens explained")
        );
        assert_eq!(sem(&n).description.as_deref(), Some("example.com"));
        w.handle_event(&Event::PointerMove(r.center()), c);
        assert_eq!(w.is_card_open(), !c.compact);
        if !c.compact {
            let n = w.layout(r, c);
            clean(&n, v, c);
            assert!(find(&n, "example.com").is_some());
        }
        w.handle_event(&Event::PointerMove(Point::new(460., 10.)), c);
        assert!(!w.is_card_open());
        click(&mut w, r.center(), c);
        assert_eq!(
            w.take_activated().as_deref(),
            Some("https://www.example.com/docs/tokens")
        );
        // Keyboard focus shows the card; Enter activates.
        let fc = focused(c, w.id());
        w.layout(r, &fc);
        assert_eq!(w.is_card_open(), !c.compact);
        w.handle_event(&key(Key::Enter), &fc);
        assert!(w.take_activated().is_some());
    });
}

#[test]
fn sources_collapse_expand_and_activate() {
    matrix(|c| {
        let mut w = Sources::new(cites());
        let v = Rect::new(0., 0., 520., 400.);
        let h0 = w
            .measure(Constraints::loose(Size::new(480., 400.)), c)
            .height;
        let r = Rect::new(20., 20., 480., h0);
        let n = w.layout(r, c);
        clean(&n, v, c);
        let header = find(&n, "Used 3 sources").expect("header");
        assert_eq!(sem(header).states.expanded, Some(false));
        click(&mut w, header.bounds.center(), c);
        assert!(w.is_expanded());
        let h1 = w
            .measure(Constraints::loose(Size::new(480., 400.)), c)
            .height;
        assert!(h1 > h0);
        let n = w.layout(Rect::new(20., 20., 480., h1), c);
        clean(&n, v, c);
        let row = find(&n, "2. Accessible hit targets").expect("row");
        assert_eq!(sem(row).role, Some(AccessRole::Link));
        click(&mut w, row.bounds.center(), c);
        assert_eq!(w.take_activated(), Some(1));
        // Keyboard: ArrowLeft on the header collapses; ArrowRight expands.
        let fc = focused(c, w.id());
        w.handle_event(&key(Key::Home), &fc);
        w.handle_event(&key(Key::ArrowLeft), &fc);
        assert!(!w.is_expanded());
        w.handle_event(&key(Key::ArrowRight), &fc);
        assert!(w.is_expanded());
        w.layout(Rect::new(20., 20., 480., h1), &fc);
        w.handle_event(&key(Key::ArrowDown), &fc);
        w.handle_event(&key(Key::Enter), &fc);
        assert_eq!(w.take_activated(), Some(0));
    });
}

// ---------------------------------------------------------------- SecureInput

#[test]
fn secure_input_masks_never_exposes_and_blocks_copy() {
    matrix(|c| {
        let mem = MemoryClipboard::with_text("pasted-token\n");
        let mut w = SecureInput::new("API key")
            .with_placeholder("sk-…")
            .with_clipboard(mem.clone());
        let v = Rect::new(0., 0., 520., 160.);
        let r = Rect::new(20., 20., 420., c.control_height());
        let fc = focused(c, w.id());
        let n = w.layout(r, &fc);
        clean(&n, v, c);
        assert_eq!(sem(&n).role, Some(AccessRole::TextBox));
        assert!(sem(&n).value.is_none());
        w.handle_event(&Event::TextInput("sk-secret".into()), &fc);
        assert_eq!(w.value(), "sk-secret");
        assert!(w.take_changed());
        let n = w.layout(r, &fc);
        clean(&n, v, c);
        assert!(sem(&n).value.is_none(), "value is never exposed");
        let dump = format!("{n:?} {w:?}");
        assert!(!dump.contains("sk-secret"), "no leaks in debug output");
        assert_eq!(
            sem(&n).description.as_deref(),
            Some("Protected field. Secret entered")
        );
        // Copy / cut swallowed (primary modifier).
        let prim = Modifiers {
            meta: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Modifiers::default()
        };
        let r1 = w.handle_event(
            &Event::KeyDown {
                keypad: false,
                key: Key::Character('c'),
                modifiers: prim,
            },
            &fc,
        );
        assert!(r1.handled);
        let mut m = mem.clone();
        assert_ne!(m.read_text().ok().flatten().as_deref(), Some("sk-secret"));
        // Paste appends trimmed text.
        w.handle_event(
            &Event::KeyDown {
                keypad: false,
                key: Key::Character('v'),
                modifiers: prim,
            },
            &fc,
        );
        assert_eq!(w.value(), "sk-secretpasted-token");
        w.handle_event(&key(Key::Backspace), &fc);
        assert_eq!(w.value(), "sk-secretpasted-toke");
    });
}

#[test]
fn secure_input_reveal_clear_and_submit() {
    matrix(|c| {
        let mut w = SecureInput::new("API key");
        let v = Rect::new(0., 0., 520., 160.);
        let r = Rect::new(20., 20., 420., c.control_height());
        let fc = focused(c, w.id());
        w.layout(r, &fc);
        w.handle_event(&Event::TextInput("abc".into()), &fc);
        let n = w.layout(r, &fc);
        clean(&n, v, c);
        let show = find(&n, "Show API key").expect("show");
        assert_eq!(sem(show).states.pressed, Some(Toggled::False));
        click(&mut w, show.bounds.center(), &fc);
        assert!(w.is_revealed());
        let n = w.layout(r, &fc);
        assert!(find(&n, "Hide API key").is_some());
        click(&mut w, Point::new(r.x + 10., r.center().y), &fc);
        w.handle_event(&key(Key::Enter), &fc);
        assert!(w.take_submitted());
        let clear = find(&n, "Clear secret").expect("clear").bounds.center();
        click(&mut w, clear, &fc);
        assert!(w.is_empty());
        let n = w.layout(r, &fc);
        assert!(find(&n, "Clear secret").is_none());
        clean(&n, v, c);
        // Tab walks field -> show -> out.
        assert!(w.handle_event(&key(Key::Tab), &fc).handled);
        assert!(!w.handle_event(&key(Key::Tab), &fc).handled);
    });
}

// ---------------------------------------------------------------- ModelSelector

fn models() -> Vec<ModelOption> {
    vec![
        ModelOption::new("a-fast", "Acme Fast", "Acme").with_capabilities(&["Tools"]),
        ModelOption::new("a-pro", "Acme Pro", "Acme")
            .with_capabilities(&["Vision", "Tools", "200k"]),
        ModelOption::new("l-mini", "Lovelace Mini", "Lovelace").with_capabilities(&["Local"]),
        ModelOption::new("l-max", "Lovelace Max", "Lovelace").with_capabilities(&["Vision"]),
    ]
}

#[test]
fn model_selector_groups_filters_and_selects() {
    matrix(|c| {
        let layers = Rc::new(RefCell::new(LayerStack::new()));
        let mut w = ModelSelector::new(models()).with_layers(layers.clone());
        let v = Rect::new(0., 0., 640., 520.);
        w.set_viewport(v);
        let size = w.measure(Constraints::loose(Size::new(300., 100.)), c);
        let r = Rect::new(24., 40., size.width, size.height);
        let n = w.layout(r, c);
        clean(&n, v, c);
        assert_eq!(sem(&n).role, Some(AccessRole::ComboBox));
        click(&mut w, r.center(), c);
        assert!(w.is_open());
        assert_eq!(
            layers.borrow().top_interactive(),
            Some(w.pop_layer_id_for_tests())
        );
        let n = w.layout(r, c);
        clean(&n, v, c);
        assert!(
            find(&n, "Acme").is_some() && find(&n, "Lovelace").is_some(),
            "provider groups"
        );
        let first = find(&n, "Acme Fast").unwrap().bounds;
        let next = find(&n, "Acme Pro").unwrap().bounds;
        assert_eq!(next.y - first.bottom(), if c.compact { 8. } else { 4. });
        assert_eq!(w.visible_models().len(), 4);
        // Type to filter (search field receives text).
        assert!(!w.handle_event(&key(Key::Character('m')), c).handled);
        w.handle_event(&Event::TextInput("max".into()), c);
        assert_eq!(w.query(), "max");
        assert_eq!(w.visible_models(), ["Lovelace Max"]);
        let n = w.layout(r, c);
        clean(&n, v, c);
        w.handle_event(&key(Key::Enter), c);
        assert!(!w.is_open());
        assert_eq!(w.selected().map(|m| m.id.as_str()), Some("l-max"));
        assert!(w.take_changed());
        // Escape closes via the layer stack.
        w.handle_event(&key(Key::ArrowDown), &focused(c, w.id()));
        assert!(w.is_open());
        w.handle_event(&key(Key::Escape), c);
        assert!(!w.is_open());
        assert!(layers.borrow().top_interactive().is_none());
    });
}

#[test]
fn model_selector_keyboard_pointer_and_a11y() {
    matrix(|c| {
        let mut w = ModelSelector::new(models());
        let v = Rect::new(0., 0., 640., 520.);
        w.set_viewport(v);
        let r = Rect::new(24., 40., 200., c.control_height());
        let fc = focused(c, w.id());
        w.layout(r, &fc);
        w.handle_event(&key(Key::Enter), &fc);
        assert!(w.is_open());
        w.handle_event(&key(Key::ArrowDown), &fc);
        w.handle_event(&key(Key::ArrowDown), &fc);
        w.handle_event(&key(Key::Enter), &fc);
        assert_eq!(w.selected().map(|m| m.id.as_str()), Some("l-mini"));
        // Pointer selection of a row.
        click(&mut w, r.center(), c);
        let n = w.layout(r, c);
        clean(&n, v, c);
        let row = find(&n, "Acme Pro").expect("row");
        assert_eq!(sem(row).role, Some(AccessRole::ListBoxOption));
        click(&mut w, row.bounds.center(), c);
        assert_eq!(w.selected().map(|m| m.id.as_str()), Some("a-pro"));
        // Assistive tech can pick without opening.
        let n = w.layout(r, c);
        let _ = n;
        w.handle_accessibility_action(w.option_id_for_tests(0), &AccessAction::Press, c);
        assert_eq!(w.selected().map(|m| m.id.as_str()), Some("a-fast"));
        // Empty search results.
        click(&mut w, r.center(), c);
        w.handle_event(&Event::TextInput("zzzz".into()), c);
        let n = w.layout(r, c);
        clean(&n, v, c);
        assert!(find(&n, "No matching models").is_some());
    });
}

#[test]
fn model_selector_scrolls_long_lists() {
    matrix(|c| {
        let many: Vec<ModelOption> = (0..30)
            .map(|i| {
                ModelOption::new(
                    &format!("m{i}"),
                    &format!("Model {i}"),
                    if i < 15 { "Acme" } else { "Lovelace" },
                )
            })
            .collect();
        let mut w = ModelSelector::new(many);
        let v = Rect::new(0., 0., 640., 480.);
        w.set_viewport(v);
        let r = Rect::new(24., 40., 200., c.control_height());
        w.layout(r, c);
        click(&mut w, r.center(), c);
        assert!(w.is_open());
        let n = w.layout(r, c);
        clean(&n, v, c);
        assert!(
            find(&n, "Model 29").is_none(),
            "off-screen rows are not materialized"
        );
        for _ in 0..40 {
            w.handle_event(&key(Key::ArrowDown), c);
        }
        let n = w.layout(r, c);
        clean(&n, v, c);
        assert!(find(&n, "Model 29").is_some());
        let _ = v;
    });
}

#[test]
fn conversation_short_history_starts_at_the_top_padding() {
    matrix(|c| {
        let mut conv = Conversation::new();
        conv.push(Message::system("Today"));
        conv.push(Message::user("Hello"));
        conv.push(Message::assistant("Hi there"));
        let v = Rect::new(0., 0., 560., 600.);
        let n = conv.layout(v, c);
        clean(&n, v, c);
        assert_eq!(conv.visible_indices(), 0..3);
        assert_eq!(conv.max_offset(), 0.);
        let first = n.children.first().expect("first message");
        assert_eq!(first.bounds.y, c.theme.spacing.s4);
    });
}

#[test]
fn a_link_pressed_while_tokens_arrive_still_activates() {
    matrix(|c| {
        let mut s = StreamingText::streaming();
        s.push("See [the notes](https://example.com/notes).\n\n");
        let h = s.fit(400., c);
        let r = Rect::new(24., 24., 400., h);
        let n = s.layout(r, c);
        let at = find(&n, "Link").expect("link").bounds.center();
        s.handle_event(&press(at), c);
        s.push("More text arrives.");
        let h = s.fit(400., c);
        s.layout(Rect::new(24., 24., 400., h), c);
        s.handle_event(&release(at), c);
        assert_eq!(
            s.take_activated_link().as_deref(),
            Some("https://example.com/notes")
        );
    });
}

/// Clipboard whose contents stay readable after a widget takes it.
#[derive(Clone, Default)]
struct Written(Rc<RefCell<String>>);
impl Clipboard for Written {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(Some(self.0.borrow().clone()))
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = text.to_owned();
        Ok(())
    }
}

#[test]
fn a_response_link_reaches_the_host_once_and_only_when_safe() {
    matrix(|c| {
        let mut conv = Conversation::new();
        conv.push(Message::assistant(
            "[Docs](https://example.com/docs) [Run](javascript:alert(1))",
        ));
        let v = Rect::new(0., 0., 560., 400.);
        let n = conv.layout(v, c);
        let link = find(&n, "Link").expect("link");
        assert_eq!(
            sem(link).description.as_deref(),
            Some("https://example.com/docs")
        );
        click(&mut conv, link.bounds.center(), c);
        assert_eq!(
            conv.take_activated_link().as_deref(),
            Some("https://example.com/docs")
        );
        assert_eq!(conv.take_activated_link(), None);
        conv.handle_accessibility_action(link.id, &AccessAction::Press, c);
        assert!(conv.take_activated_link().is_some());
    });
}

#[test]
fn response_links_are_reachable_with_tab() {
    matrix(|c| {
        let mut m = Message::assistant("[Docs](https://example.com/docs)");
        let h = m.fit(400., c);
        m.layout(Rect::new(0., 0., 400., h), c);
        assert!(m.is_focusable());
        m.focus_edge(true);
        let fc = focused(c, m.id());
        m.handle_event(&key(Key::Enter), &fc);
        assert!(m.take_activated_link().is_some());
    });
}

#[test]
fn copy_while_streaming_writes_the_text_on_screen() {
    matrix(|c| {
        let clip = Written::default();
        let mut m = Message::assistant_streaming()
            .with_actions(MessageActions::standard().with_clipboard(clip.clone()));
        m.push_token("Partial ");
        m.push_token("answer");
        let h = m.fit(400., c);
        let r = Rect::new(0., 100., 400., h);
        m.layout(r, c);
        m.handle_event(&Event::PointerMove(r.center()), c);
        let n = m.layout(r, c);
        let copy = find(&n, "Copy message").expect("copy").bounds.center();
        click(&mut m, copy, c);
        assert_eq!(clip.0.borrow().as_str(), "Partial answer");
        assert_eq!(m.take_action(), Some(MessageActionEvent::Copy));
    });
}

#[test]
fn a_repeated_regenerate_press_queues_one_command() {
    matrix(|c| {
        let mut m = Message::assistant("Done").with_actions(MessageActions::standard());
        let h = m.fit(400., c);
        let r = Rect::new(0., 100., 400., h);
        m.layout(r, c);
        m.handle_event(&Event::PointerMove(r.center()), c);
        let n = m.layout(r, c);
        let at = find(&n, "Regenerate response").expect("button").bounds;
        click(&mut m, at.center(), c);
        click(&mut m, at.center(), c);
        assert_eq!(m.take_action(), Some(MessageActionEvent::Regenerate));
        assert_eq!(m.take_action(), None);
    });
}

#[test]
fn the_reaction_picker_of_a_message_works_with_a_pointer() {
    matrix(|c| {
        let mut m = Message::assistant("Done").with_actions(
            MessageActions::new([MessageAction::React]).with_reactions(["Agree", "Disagree"]),
        );
        let h = m.fit(400., c);
        let r = Rect::new(0., 200., 400., h);
        m.layout(r, c);
        m.handle_event(&Event::PointerMove(r.center()), c);
        let n = m.layout(r, c);
        let open = find(&n, "Add reaction").expect("button").bounds.center();
        click(&mut m, open, c);
        let n = m.layout(r, c);
        let choice = find(&n, "Disagree").expect("choice").bounds.center();
        click(&mut m, choice, c);
        assert_eq!(m.take_action(), Some(MessageActionEvent::React(1)));
    });
}

#[test]
fn citations_show_the_host_a_link_really_leads_to() {
    for (url, host) in [
        ("https://google.com@evil.example/a", "evil.example"),
        ("https://www.example.com/docs", "example.com"),
        ("javascript:x://google.com", ""),
        ("file:///etc/passwd", ""),
    ] {
        assert_eq!(Citation::new("t", url, "s").host(), host, "{url}");
    }
    matrix(|c| {
        let mut w = InlineCitation::new(1, Citation::new("t", "javascript:x://google.com", "s"));
        let fc = focused(c, w.id());
        w.layout(Rect::new(0., 0., 44., 44.), &fc);
        w.handle_event(&key(Key::Enter), &fc);
        assert_eq!(w.take_activated(), None);
    });
}

#[test]
fn citation_card_repaints_on_hover_changes_and_opens_on_long_press() {
    matrix(|c| {
        let mut w = InlineCitation::new(1, cites().remove(0));
        let r = Rect::new(40., 200., 44., 44.);
        w.layout(r, c);
        let away = Event::PointerMove(Point::new(400., 10.));
        assert!(!w.handle_event(&away, c).needs_repaint);
        w.handle_event(&Event::ContextMenu { pos: r.center() }, c);
        assert!(w.is_card_open());
    });
}

#[test]
fn layout_keeps_node_ids_from_one_pass_to_the_next() {
    fn ids(n: &LayoutNode, out: &mut Vec<WidgetId>) {
        out.push(n.id);
        n.children.iter().for_each(|c| ids(c, out));
    }
    fn stable(w: &mut dyn Widget, r: Rect, c: &UiContext<'_>) {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        ids(&w.layout(r, c), &mut a);
        ids(&w.layout(r, c), &mut b);
        assert_eq!(a, b);
    }
    matrix(|c| {
        let r = Rect::new(20., 20., 440., 300.);
        let mut message = Message::user("Hi")
            .with_author("Ada Lovelace")
            .with_attachments(["a.txt", "b.txt"]);
        stable(&mut message, r, c);
        stable(&mut ReasoningEffort::standard(), r, c);
        let mut prompt = PromptInput::new().with_attachments(["a.txt"]);
        stable(&mut prompt, r, c);
        let mut card = InlineCitation::new(1, cites().remove(0));
        card.layout(r, c);
        card.handle_event(&Event::ContextMenu { pos: r.center() }, c);
        stable(&mut card, r, c);
    });
}

#[test]
fn the_second_click_of_a_double_click_does_not_stop_the_reply_just_sent() {
    matrix(|c| {
        let mut w = PromptInput::new().with_value("Hello");
        let h = w.fit(520., c);
        let r = Rect::new(20., 20., 520., h);
        let n = w.layout(r, c);
        let send = find(&n, "Send message").expect("send").bounds.center();
        click(&mut w, send, c);
        assert!(w.take_submitted().is_some());
        w.set_generating(true);
        w.layout(r, c);
        w.handle_event(&press(send), c);
        w.handle_event(
            &Event::MultiClick {
                pos: send,
                button: MouseButton::Left,
                count: 2,
                modifiers: Modifiers::default(),
            },
            c,
        );
        w.handle_event(&release(send), c);
        assert!(!w.take_stop_requested());
    });
}

#[test]
fn only_the_primary_button_presses_artifact_actions() {
    matrix(|c| {
        let mut w = ArtifactCard::markdown("notes.md", "# Notes");
        let r = Rect::new(20., 20., 480., 360.);
        w.layout(r, c);
        let at = w.action_bounds(ArtifactAction::Download).center();
        for button in [MouseButton::Right, MouseButton::Middle] {
            let modifiers = Modifiers::default();
            w.handle_event(
                &Event::PointerDown {
                    pos: at,
                    button,
                    modifiers,
                },
                c,
            );
            w.handle_event(
                &Event::PointerUp {
                    pos: at,
                    button,
                    modifiers,
                },
                c,
            );
        }
        assert!(w.take_actions().is_empty());
    });
}

#[test]
fn a_clipped_file_name_keeps_its_extension() {
    let pixels = |name: &str| {
        let theme = Theme::default_dark();
        let mut h = rusty_gui::platform::headless::HeadlessHost::new(
            Message::user("x").with_attachments([name]),
            theme,
            240,
            200,
            2.,
            false,
        );
        h.layout();
        h.render().data
    };
    let stem = "quarterly-report-final-final".repeat(3);
    assert!(pixels(&format!("{stem}.exe")) != pixels(&format!("{stem}.pdf")));
}

#[test]
fn scrolling_up_past_unmeasured_messages_does_not_jump() {
    matrix(|c| {
        let mut conv = Conversation::new();
        for i in 0..40 {
            conv.push(Message::assistant(format!(
                "Message {i}\n\n{}",
                "A paragraph long enough to wrap over several lines. ".repeat(12)
            )));
        }
        let v = Rect::new(0., 0., 420., 400.);
        conv.layout(v, c);
        for _ in 0..60 {
            let shown = conv.visible_indices();
            let Some(anchor) = shown.end.checked_sub(1) else {
                panic!("nothing shown");
            };
            let before = conv.message(anchor).expect("message").bounds().y;
            conv.handle_event(
                &Event::Scroll {
                    pos: v.center(),
                    delta_x: 0.,
                    delta_y: -60.,
                    modifiers: Modifiers::default(),
                },
                c,
            );
            conv.layout(v, c);
            if conv.scroll_offset() <= 0. {
                break;
            }
            if conv.visible_indices().contains(&anchor) {
                let after = conv.message(anchor).expect("message").bounds().y;
                assert!((after - before - 60.).abs() < 1., "{before} -> {after}");
            }
        }
    });
}

#[test]
fn a_revealed_secret_hides_again_on_submit_blur_and_clear() {
    matrix(|c| {
        let mut w = SecureInput::new("API key");
        w.layout(Rect::new(0., 0., 320., c.control_height()), c);
        let fc = focused(c, w.id());
        w.set_value("secret");
        w.set_revealed(true);
        w.handle_event(&key(Key::Enter), &fc);
        assert!(!w.is_revealed());
        w.set_revealed(true);
        w.handle_event(&Event::FocusLost, c);
        assert!(!w.is_revealed());
        w.set_revealed(true);
        w.clear();
        assert!(!w.is_revealed());
    });
}

#[test]
fn resting_the_pointer_over_an_open_model_list_does_not_repaint() {
    matrix(|c| {
        let many: Vec<ModelOption> = (0..5_000)
            .map(|i| ModelOption::new(&format!("m{i}"), &format!("Model {i}"), "Acme"))
            .collect();
        let mut w = ModelSelector::new(many);
        w.set_viewport(Rect::new(0., 0., 640., 520.));
        let r = Rect::new(24., 40., 200., c.control_height());
        w.layout(r, c);
        click(&mut w, r.center(), c);
        let n = w.layout(r, c);
        let row = find(&n, "Model 1").expect("row").bounds.center();
        w.handle_event(&Event::PointerMove(row), c);
        assert!(!w.handle_event(&Event::PointerMove(row), c).needs_repaint);
        click(&mut w, row, c);
        assert_eq!(w.selected().map(|m| m.name.as_str()), Some("Model 1"));
    });
}

#[test]
fn prompt_resizes_a_long_draft_and_resets_without_losing_actions() {
    matrix(|c| {
        let mut w = PromptInput::new()
            .with_min_lines(2)
            .with_max_lines(12)
            .with_resizing(true)
            .with_tool(Button::new("Attach"));
        let width = if c.compact { 320. } else { 560. };
        let v = Rect::new(0., 0., width, 400.);
        let empty = w.fit(width, c);
        let draft = "long line\n".repeat(80);
        w.set_value(&draft);
        let grown = w.fit(width, c);
        assert!(grown > empty);
        let fc = focused(c, w.id());
        let n = w.layout(v, &fc);
        clean(&n, v, c);
        if c.compact {
            assert!(find(&n, "Resize prompt").is_none());
            w.set_height_override(Some(80.));
            assert_eq!(w.fit(width, c), grown);
            let send = find(&n, "Send message").unwrap().bounds.center();
            rusty_gui::input::with_pointer_info(PointerInfo::new(1, PointerKind::Touch), || {
                click(&mut w, send, &fc)
            });
            assert_eq!(w.take_submitted().unwrap().text, draft);
            return;
        }
        let grip = find(&n, "Resize prompt").unwrap();
        assert_eq!(sem(grip).role, Some(AccessRole::Slider));
        assert!(grip.bounds.height >= 24.);
        let p = grip.bounds.center();
        let to = Point::new(p.x, p.y + 72.);
        w.handle_event(&press(p), &fc);
        w.handle_event(&Event::PointerMove(to), &fc);
        assert!(w.take_height_change().is_none());
        w.handle_event(&release(to), &fc);
        let reduced = w.take_height_change().unwrap().unwrap();
        assert!(w.fit(width, c) < grown);
        w.layout(v, &fc);
        w.handle_event(&key(Key::ArrowUp), &fc);
        assert!(w.take_height_change().unwrap().unwrap() > reduced);
        w.handle_event(&key(Key::Enter), &fc);
        assert_eq!(w.take_height_change(), Some(None));
        assert_eq!(w.fit(width, c), grown);
        assert!(w.take_submitted().is_none());
        w.handle_accessibility_action(grip.id, &AccessAction::SetValueNumber(900.), &fc);
        assert!(w.take_height_change().unwrap().unwrap() < v.height);
        w.set_generating(true);
        let n = w.layout(v, &fc);
        clean(&n, v, c);
        for name in ["Attach", "Stop generating"] {
            assert!(find(&n, name).unwrap().bounds.bottom() <= v.bottom());
        }
        w.handle_event(
            &Event::MultiClick {
                pos: p,
                button: MouseButton::Left,
                count: 2,
                modifiers: Modifiers::default(),
            },
            &fc,
        );
        assert_eq!(w.take_height_change(), Some(None));
        let tight = Rect::new(0., 0., width, 100.);
        w.fit_within(width, tight.height, c);
        let n = w.layout(tight, &fc);
        assert!(find(&n, "Resize prompt").is_none());
        assert!(find(&n, "Stop generating").unwrap().bounds.bottom() <= tight.bottom());
        clean(&n, tight, c);
        assert_eq!(w.value(), draft);
    });
}

#[test]
fn a_late_remove_or_stop_never_sends_a_draft() {
    let draft = PromptInput::new()
        .with_value("Still editing")
        .with_resizing(true)
        .with_attachments(["photo.png"]);
    let mut h =
        platform::headless::HeadlessHost::new(draft, Theme::default_dark(), 440, 320, 2., false);
    let remove = h
        .accessibility_tree()
        .find_by_name("Remove photo.png")
        .unwrap()
        .id;
    assert!(
        h.perform_accessibility_action(remove, &AccessAction::Press)
            .handled
    );
    assert!(h.widget.attachments().is_empty());
    h.layout();
    h.perform_accessibility_action(remove, &AccessAction::Press);
    assert!(h.widget.take_submitted().is_none());

    h.widget.set_generating(true);
    let tree = h.accessibility_tree();
    let stop = tree.find_by_name("Stop generating").unwrap();
    h.dispatch(&press(stop.bounds.center()));
    h.widget.set_generating(false);
    h.layout();
    h.dispatch(&release(stop.bounds.center()));
    h.perform_accessibility_action(stop.id, &AccessAction::Press);
    assert!(h.widget.take_submitted().is_none());
    h.click_on("Send message").unwrap();
    assert_eq!(h.widget.take_submitted().unwrap().text, "Still editing");
}
