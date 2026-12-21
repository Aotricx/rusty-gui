//! A realistic agent chat screen plus a states sheet for the conversation components.
//!
//! Run live:
//!   cargo run --release --example agent_conversation
//!
//! Render audited 2x PNG snapshots headlessly:
//!   cargo run --example agent_conversation -- --snapshot .private/evidence/agent-conversation-dark.png
//!   cargo run --example agent_conversation -- --snapshot .private/evidence/agent-conversation-light.png --light
//!   (add `--model-open` to snapshot with the model selector popup open)

use std::{cell::RefCell, env, rc::Rc};

use rusty_gui::clipboard::MemoryClipboard;
use rusty_gui::font;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

const REPLY: &str = "Here is a short plan:\n\n1. Read tokens from `ctx.theme` only.\n2. Keep targets at 24px (44px compact).\n3. Verify with `audit_tree` in all four modes.\n\nThat keeps every surface calm and accessible.";

/// Focusable children, in tab order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slot {
    Conversation,
    Suggestions,
    Prompt,
    Effort,
    Usage(usize),
    Citation(usize),
    Sources,
    Actions,
    Secure(usize),
}

/// The agent chat screen, public so the film recorder can drive it.
pub struct Demo {
    id: WidgetId,
    conv: Conversation,
    suggestions: Suggestions,
    prompt: PromptInput,
    effort: ReasoningEffort,
    usage: [ContextUsage; 3],
    citations: [InlineCitation; 3],
    sources: Sources,
    actions: MessageActions,
    secure: [SecureInput; 2],
    rects: Vec<(Slot, Rect, bool)>,
    labels: Vec<(Rect, &'static str)>,
    focus: Option<Slot>,
    captured: Option<Slot>,
    stream: Option<(usize, usize, f32)>,
}

fn cites() -> Vec<Citation> {
    vec![
        Citation::new(
            "Design tokens, explained",
            "https://www.example.com/docs/tokens",
            "Tokens are named design decisions shared across every surface, state and theme.",
        ),
        Citation::new(
            "Accessible hit targets",
            "https://example.org/a11y/targets",
            "Interactive targets should be at least 24 CSS pixels, and 44 on touch screens.",
        ),
        Citation::new(
            "Calm motion guidelines",
            "https://example.net/motion",
            "Keep transitions under 240 milliseconds and never overshoot.",
        ),
    ]
}

impl Demo {
    /// Builds the demo with seeded conversation fixtures.
    pub fn new(layers: &Rc<RefCell<LayerStack>>) -> Self {
        let clip = MemoryClipboard::new();
        let mut conv =
            Conversation::new().with_empty_state("Ask anything", "Messages appear here.");
        conv.push(Message::system("Today · Conversation with Acme Pro"));
        conv.push(
            Message::user("Can you summarize the layout rules for the new composer?")
                .with_author("Ada Lovelace")
                .with_timestamp("10:42")
                .with_attachments([
                    "layout-notes.md",
                    "composer.png",
                    "budget-2026.csv",
                    "extra.txt",
                ]),
        );
        conv.push(
            Message::assistant(
                "Sure. The composer follows three rules:\n\n- **Tokens only** — colors, radii and spacing come from the theme.\n- **Calm motion** — nothing animates longer than 240ms.\n- **Keyboard parity** — every control works without a pointer.\n\n```rust\nlet h = ctx.control_height();\n```",
            )
            .with_author("Assistant")
            .with_timestamp("10:43")
            .with_avatar(Avatar::new("Assistant"))
            .with_attachments(["summary.md"])
            .with_actions(
                MessageActions::new([
                    MessageAction::Copy,
                    MessageAction::Regenerate,
                    MessageAction::Edit,
                    MessageAction::Like,
                    MessageAction::Dislike,
                    MessageAction::React,
                ])
                .with_branches(2, 3)
                .with_reactions(["Helpful", "Clear", "Funny"])
                .with_layers(layers.clone())
                .with_clipboard(clip.clone()),
            ),
        );
        conv.push(Message::error(
            "The request timed out. Try again in a moment.",
        ));
        let streaming = conv.push(
            Message::assistant_streaming()
                .with_author("Assistant")
                .with_timestamp("10:44")
                .with_avatar(Avatar::new("Assistant")),
        );
        if let Some(m) = conv.message_mut(streaming) {
            m.push_token("Checking the composer against the four probe modes");
            m.push_token(" — dark and light, desktop and compact — and");
            m.push_token(" it passes with **zero findings**.");
        }
        let models = vec![
            ModelOption::new("acme-fast", "Acme Fast", "Acme").with_capabilities(&["Tools"]),
            ModelOption::new("acme-pro", "Acme Pro", "Acme")
                .with_capabilities(&["Vision", "Tools", "200k"]),
            ModelOption::new("lovelace-mini", "Lovelace Mini", "Lovelace")
                .with_capabilities(&["Local"]),
            ModelOption::new("lovelace-max", "Lovelace Max", "Lovelace")
                .with_capabilities(&["Vision", "Reasoning"]),
        ];
        let mut selector = ModelSelector::new(models)
            .with_selected("acme-pro")
            .with_layers(layers.clone());
        selector.set_viewport(Rect::new(0., 0., 1180., 860.));
        let prompt = PromptInput::new()
            .with_placeholder("Message the assistant")
            .with_clipboard(clip.clone())
            .with_limit(4000)
            .with_attachments(["design-brief.pdf"])
            .with_model_selector(selector);
        let usage = [
            ContextUsage::new(12_400, 200_000)
                .with_breakdown([
                    ("System prompt", 2_000),
                    ("Messages", 8_400),
                    ("Tools", 2_000),
                ])
                .with_layers(layers.clone()),
            ContextUsage::new(160_000, 200_000)
                .with_breakdown([
                    ("System prompt", 2_000),
                    ("Messages", 140_000),
                    ("Tools", 18_000),
                ])
                .with_layers(layers.clone()),
            ContextUsage::new(190_000, 200_000).with_layers(layers.clone()),
        ];
        let cs = cites();
        let citations = [
            InlineCitation::new(1, cs[0].clone()).with_layers(layers.clone()),
            InlineCitation::new(2, cs[1].clone()).with_layers(layers.clone()),
            InlineCitation::new(3, cs[2].clone()).with_layers(layers.clone()),
        ];
        let mut secure = [
            SecureInput::new("API key")
                .with_placeholder("sk-example-…")
                .with_clipboard(clip.clone()),
            SecureInput::new("Access token").with_clipboard(clip.clone()),
        ];
        secure[1].set_value("example-token-1234");
        Self {
            id: WidgetId::next(),
            conv,
            suggestions: Suggestions::new([
                "Summarize this thread",
                "Explain the probe findings",
                "Write a test",
                "Draft a changelog entry",
                "Review accessibility",
            ]),
            prompt,
            effort: ReasoningEffort::standard(),
            usage,
            citations,
            sources: Sources::new(cs).with_expanded(true),
            actions: MessageActions::standard()
                .with_branches(1, 2)
                .with_clipboard(clip),
            secure,
            rects: Vec::new(),
            labels: Vec::new(),
            focus: None,
            captured: None,
            stream: None,
        }
    }

    fn child(&mut self, slot: Slot) -> &mut dyn Widget {
        match slot {
            Slot::Conversation => &mut self.conv,
            Slot::Suggestions => &mut self.suggestions,
            Slot::Prompt => &mut self.prompt,
            Slot::Effort => &mut self.effort,
            Slot::Usage(i) => &mut self.usage[i],
            Slot::Citation(i) => &mut self.citations[i],
            Slot::Sources => &mut self.sources,
            Slot::Actions => &mut self.actions,
            Slot::Secure(i) => &mut self.secure[i],
        }
    }
    fn child_id(&mut self, slot: Slot) -> WidgetId {
        self.child(slot).id()
    }
    fn ctx_for<'a>(&mut self, slot: Slot, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focused =
            (ctx.is_focused(self.id) && self.focus == Some(slot)).then(|| self.child_id(slot));
        UiContext { focused, ..*ctx }
    }
    fn start_stream(&mut self) {
        let i = self.conv.push(
            Message::assistant_streaming()
                .with_author("Assistant")
                .with_avatar(Avatar::new("Assistant"))
                .with_actions(MessageActions::standard()),
        );
        self.stream = Some((i, 0, 0.));
        self.conv.scroll_to_bottom();
        self.prompt.set_generating(true);
    }
    fn stop_stream(&mut self) {
        if let Some((i, _, _)) = self.stream.take() {
            if let Some(m) = self.conv.message_mut(i) {
                m.finish_stream();
            }
        }
        self.prompt.set_generating(false);
    }
    fn pump(&mut self, dt: f32) -> bool {
        let Some((i, pos, acc)) = self.stream else {
            return false;
        };
        let acc = acc + dt;
        let mut pos = pos;
        let tokens: Vec<&str> = REPLY.split_inclusive(' ').collect();
        let mut acc2 = acc;
        while acc2 >= 45. && pos < tokens.len() {
            if let Some(m) = self.conv.message_mut(i) {
                m.push_token(tokens[pos]);
            }
            pos += 1;
            acc2 -= 45.;
        }
        if pos >= tokens.len() {
            self.stop_stream();
            return false;
        }
        self.stream = Some((i, pos, acc2));
        true
    }
    fn after_input(&mut self) {
        if let Some(sub) = self.prompt.take_submitted() {
            self.conv.push(
                Message::user(sub.text)
                    .with_author("Ada Lovelace")
                    .with_attachments(sub.attachments),
            );
            self.start_stream();
        }
        if self.prompt.take_stop_requested() {
            self.stop_stream();
        }
        if let Some(text) = self.suggestions.take_selected() {
            self.prompt.set_value(text);
        }
    }
}

fn has_overlay(n: &LayoutNode) -> bool {
    (n.role == WidgetRole::Overlay && n.bounds.width > 0. && n.bounds.height > 0.)
        || n.children.iter().any(has_overlay)
}

impl Widget for Demo {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(1120., 800.))
    }
    fn layout(&mut self, b: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let s = ctx.theme.spacing;
        let g = s.s4;
        let side_w = s.s8 * 11.;
        let left = Rect::new(b.x, b.y, b.width - side_w - g, b.height);
        let right = Rect::new(left.right() + g, b.y, side_w, b.height);
        let loose = |w: f32| Constraints::loose(Size::new(w, f32::MAX));
        let prompt_h = self.prompt.measure(loose(left.width), ctx).height;
        let sug_h = ctx.control_height();
        let mut plan: Vec<(Slot, Rect)> = Vec::new();
        let prompt_r = Rect::new(left.x, left.bottom() - prompt_h, left.width, prompt_h);
        let sug_r = Rect::new(left.x, prompt_r.y - s.s2 - sug_h, left.width, sug_h);
        let conv_r = Rect::new(
            left.x,
            left.y,
            left.width,
            (sug_r.y - s.s3 - left.y).max(0.),
        );
        plan.push((Slot::Conversation, conv_r));
        plan.push((Slot::Suggestions, sug_r));
        plan.push((Slot::Prompt, prompt_r));
        // Right column: a states sheet.
        let label_h = font::line_height(ctx.theme.type_scale.label) + s.s1;
        let mut labels = Vec::new();
        let mut y = right.y;
        let section = |name: &'static str, y: &mut f32, labels: &mut Vec<(Rect, &'static str)>| {
            labels.push((Rect::new(right.x, *y, right.width, label_h), name));
            *y += label_h;
        };
        section("Reasoning effort", &mut y, &mut labels);
        let h = self.effort.measure(loose(right.width), ctx).height;
        plan.push((Slot::Effort, Rect::new(right.x, y, right.width, h)));
        y += h + s.s4;
        section(
            "Context usage (ok · warning · critical)",
            &mut y,
            &mut labels,
        );
        for (i, usage) in self.usage.iter().enumerate() {
            let sz = usage.measure(loose(right.width), ctx);
            plan.push((Slot::Usage(i), Rect::new(right.x, y, sz.width, sz.height)));
            y += sz.height + s.s1;
        }
        y += s.s3;
        section("Inline citations and sources", &mut y, &mut labels);
        let mut x = right.x;
        let mut row_h: f32 = 0.;
        for (i, citation) in self.citations.iter().enumerate() {
            let sz = citation.measure(loose(right.width), ctx);
            plan.push((Slot::Citation(i), Rect::new(x, y, sz.width, sz.height)));
            x += sz.width + s.s2;
            row_h = row_h.max(sz.height);
        }
        y += row_h + s.s2;
        let h = self.sources.measure(loose(right.width), ctx).height;
        plan.push((Slot::Sources, Rect::new(right.x, y, right.width, h)));
        y += h + s.s4;
        section("Message actions", &mut y, &mut labels);
        let sz = self.actions.measure(loose(right.width), ctx);
        plan.push((Slot::Actions, Rect::new(right.x, y, sz.width, sz.height)));
        y += sz.height + s.s4;
        section("Secure input (empty · filled)", &mut y, &mut labels);
        for i in 0..2 {
            let h = ctx.control_height();
            plan.push((Slot::Secure(i), Rect::new(right.x, y, right.width, h)));
            y += h + s.s2;
        }
        self.labels = labels;
        self.actions.set_revealed(true);
        let mut nodes = Vec::new();
        self.rects.clear();
        for (slot, r) in plan {
            let fc = self.ctx_for(slot, ctx);
            let node = self.child(slot).layout(r, &fc);
            self.rects.push((slot, r, has_overlay(&node)));
            nodes.push(node);
        }
        LayoutNode::new(self.id, "AgentConversationDemo", WidgetRole::Container, b)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        for (r, text) in &self.labels {
            c.draw_text(
                text,
                Point::new(r.x, r.y),
                t.type_scale.label,
                FontWeight::SemiBold,
                t.palette.muted,
            );
        }
        // Children are painted in plan order; overlays of later widgets may cover earlier ones.
        for (slot, _, _) in self.rects.iter().filter(|(_, _, o)| !*o) {
            let focused =
                (ctx.is_focused(self.id) && self.focus == Some(*slot)).then(|| self.id_of(*slot));
            let fc = UiContext { focused, ..*ctx };
            self.paint_slot(*slot, c, &fc);
        }
        for (slot, _, _) in self.rects.iter().filter(|(_, _, o)| *o) {
            let focused =
                (ctx.is_focused(self.id) && self.focus == Some(*slot)).then(|| self.id_of(*slot));
            let fc = UiContext { focused, ..*ctx };
            self.paint_slot(*slot, c, &fc);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut resp = EventResponse::IGNORED;
        if let Event::Tick { dt_ms } = e {
            let running = self.pump(*dt_ms);
            resp.needs_repaint |= self.stream.is_some() || running;
            for k in 0..self.rects.len() {
                let slot = self.rects[k].0;
                let fc = self.ctx_for(slot, ctx);
                resp = resp.merge(self.child(slot).handle_event(e, &fc));
            }
            resp.request_tick |= self.stream.is_some();
            return resp;
        }
        let pos = match e {
            Event::PointerMove(p) => Some(*p),
            Event::PointerDown { pos, .. }
            | Event::PointerUp { pos, .. }
            | Event::MultiClick { pos, .. }
            | Event::Scroll { pos, .. } => Some(*pos),
            _ => None,
        };
        let overlay = self.rects.iter().find(|(_, _, o)| *o).map(|(s, _, _)| *s);
        let target = if let Some(pos) = pos {
            overlay.or(self.captured).or_else(|| {
                self.rects
                    .iter()
                    .rev()
                    .find(|(_, r, _)| r.inflate(2.).contains_half_open(pos))
                    .map(|(s, _, _)| *s)
            })
        } else {
            self.focus
        };
        match e {
            Event::PointerMove(_) => {
                // Everyone hears pointer moves so hover clears when the pointer leaves.
                for k in 0..self.rects.len() {
                    let slot = self.rects[k].0;
                    let fc = self.ctx_for(slot, ctx);
                    resp = resp.merge(self.child(slot).handle_event(e, &fc));
                }
                self.after_input();
                return resp;
            }
            Event::FocusLost => {
                for k in 0..self.rects.len() {
                    let slot = self.rects[k].0;
                    let fc = self.ctx_for(slot, ctx);
                    resp = resp.merge(self.child(slot).handle_event(e, &fc));
                }
                self.focus = None;
                return resp;
            }
            _ => {}
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if ctx.is_focused(self.id) {
                if let Some(slot) = self.focus {
                    let fc = self.ctx_for(slot, ctx);
                    let r = self.child(slot).handle_event(e, &fc);
                    if r.handled {
                        return r;
                    }
                }
                let order: Vec<Slot> = self.rects.iter().map(|(s, _, _)| *s).collect();
                let pos = self.focus.and_then(|f| order.iter().position(|&s| s == f));
                let next = match (pos, modifiers.shift) {
                    (None, false) => Some(0),
                    (None, true) => order.len().checked_sub(1),
                    (Some(p), false) => Some(p + 1).filter(|&n| n < order.len()),
                    (Some(p), true) => p.checked_sub(1),
                };
                if let Some(slot) = self.focus {
                    self.child(slot).handle_event(&Event::FocusLost, ctx);
                }
                self.focus = next.map(|n| order[n]);
                if let Some(slot) = self.focus {
                    // Re-deliver Tab so the new child positions its own keyboard cursor.
                    let fc = self.ctx_for(slot, ctx);
                    self.child(slot).handle_event(e, &fc);
                }
                return EventResponse {
                    request_focus: self.focus.is_some(),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        if let Some(slot) = target {
            if matches!(e, Event::PointerDown { .. }) {
                self.focus = Some(slot);
                self.captured = Some(slot);
            }
            if matches!(e, Event::PointerUp { .. }) {
                self.captured = None;
            }
            let mut fc = self.ctx_for(slot, ctx);
            if matches!(e, Event::PointerDown { .. }) {
                fc.focused = Some(self.child_id(slot));
            }
            let r = self.child(slot).handle_event(e, &fc);
            if r.request_focus {
                self.focus = Some(slot);
            }
            if matches!(e, Event::PointerDown { .. }) && !r.handled && !r.request_focus {
                self.focus = None;
            }
            resp = resp.merge(r);
        }
        if matches!(e, Event::PointerDown { .. }) {
            // Other widgets lose keyboard focus (and close transient cards).
            for k in 0..self.rects.len() {
                let slot = self.rects[k].0;
                if Some(slot) != target {
                    self.child(slot).handle_event(&Event::FocusLost, ctx);
                }
            }
        }
        self.after_input();
        resp.request_tick |= self.stream.is_some();
        resp.request_focus |= self.focus.is_some();
        resp
    }
}

impl Demo {
    fn id_of(&self, slot: Slot) -> WidgetId {
        match slot {
            Slot::Conversation => self.conv.id(),
            Slot::Suggestions => self.suggestions.id(),
            Slot::Prompt => self.prompt.id(),
            Slot::Effort => self.effort.id(),
            Slot::Usage(i) => self.usage[i].id(),
            Slot::Citation(i) => self.citations[i].id(),
            Slot::Sources => self.sources.id(),
            Slot::Actions => self.actions.id(),
            Slot::Secure(i) => self.secure[i].id(),
        }
    }
    fn paint_slot(&self, slot: Slot, c: &mut Canvas<'_>, fc: &UiContext<'_>) {
        match slot {
            Slot::Conversation => self.conv.paint(c, fc),
            Slot::Suggestions => self.suggestions.paint(c, fc),
            Slot::Prompt => self.prompt.paint(c, fc),
            Slot::Effort => self.effort.paint(c, fc),
            Slot::Usage(i) => self.usage[i].paint(c, fc),
            Slot::Citation(i) => self.citations[i].paint(c, fc),
            Slot::Sources => self.sources.paint(c, fc),
            Slot::Actions => self.actions.paint(c, fc),
            Slot::Secure(i) => self.secure[i].paint(c, fc),
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let layers = Rc::new(RefCell::new(LayerStack::new()));
    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let out = args
            .get(pos + 1)
            .map_or(".private/evidence/agent-conversation.png", String::as_str);
        let compact = args.iter().any(|a| a == "--compact");
        let mut host = HeadlessHost::new(Demo::new(&layers), theme, 1180, 860, 2.0, compact);
        let node = host.layout();
        if args.iter().any(|a| a == "--model-open") {
            if let Some(trigger) = find(&node, "Model") {
                let p = trigger.bounds.center();
                for e in [
                    Event::PointerDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    },
                    Event::PointerUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    },
                ] {
                    host.dispatch(&e);
                }
            }
        }

        if args.iter().any(|a| a == "--hover") {
            if let Some(m) = find(&node, "Assistant message") {
                host.dispatch(&Event::PointerMove(m.bounds.center()));
            }
        }
        if args.iter().any(|a| a == "--focus") {
            // Show keyboard focus geometry: Tab into the conversation, then the first action.
            for _ in 0..6 {
                host.dispatch(&Event::KeyDown {
                    keypad: false,
                    key: Key::Tab,
                    modifiers: Modifiers::default(),
                });
            }
        }
        let findings = host.audit();
        assert!(findings.is_empty(), "probe audit failed: {findings:#?}");
        if let Err(err) = host.render_to_png(out) {
            eprintln!("Failed to save snapshot: {err}");
            std::process::exit(1);
        }
        println!("Saved audited 2x snapshot to {out}");
        return;
    }
    let config = WindowConfig::desktop("Agent conversation — rusty-gui", 1180, 860, theme);
    if let Err(err) = run_window(config, Demo::new(&layers)) {
        eprintln!("{err}");
    }
}

fn find<'a>(n: &'a LayoutNode, label: &str) -> Option<&'a LayoutNode> {
    if n.label == label {
        return Some(n);
    }
    n.children.iter().find_map(|c| find(c, label))
}
