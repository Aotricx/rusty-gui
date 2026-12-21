//! Developer artifacts and agent presence: file tree, stack trace, test results, voice session,
//! orbs, generative avatars, activity indicators and artifact cards.
//!
//! Run live:
//!   cargo run --release --example agent_artifacts
//!
//! Render audited 2x PNG snapshots headlessly (add `--states` for the states sheet):
//!   cargo run --example agent_artifacts -- --snapshot .private/evidence/agent-artifacts-dark.png
//!   cargo run --example agent_artifacts -- --snapshot .private/evidence/agent-artifacts-light.png --light

use rusty_gui::AccessAction;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::widgets::{TableColumn, TableRow};
use std::env;

/// Creates the shared conversation content shown in the voice panel.
fn voice() -> VoiceSession {
    let mut v = VoiceSession::new();
    v.push_caption("You", "What changed in the last build?");
    v.push_caption("Agent", "Two tests failed in the parser suite.");
    v.set_interim("You", "Can you open the first");
    v.set_agent_state(OrbState::Speaking);
    v.set_level(0.62);
    v.set_elapsed("02:14");
    v
}

fn file_tree() -> FileTree {
    FileTree::new(vec![
        FileNode::folder(
            "src",
            vec![
                FileNode::file("main.rs").with_change(FileChange::Modified),
                FileNode::file("lib.rs").with_change(FileChange::Added),
                FileNode::folder(
                    "widgets",
                    vec![
                        FileNode::file("button.rs"),
                        FileNode::file("tree.rs").with_change(FileChange::Added),
                    ],
                )
                .with_expanded(true),
                FileNode::file("legacy.rs").with_change(FileChange::Deleted),
            ],
        )
        .with_expanded(true),
        FileNode::lazy_folder("docs"),
        FileNode::folder("tests", vec![FileNode::file("tree.rs")]),
        FileNode::file("Cargo.toml").with_change(FileChange::Modified),
        FileNode::file("README.md"),
    ])
    .with_name("Project files")
}

fn stack_trace() -> StackTrace {
    StackTrace::parse(
        "TypeError: Cannot read properties of undefined (reading 'id')\n\
         \x20   at renderRow (src/components/list.ts:42:13)\n\
         \x20   at update (node_modules/ui-kit/dist/index.js:310:5)\n\
         \x20   at flush (node_modules/ui-kit/dist/index.js:88:2)\n\
         \x20   at onSelect (src/app.ts:118:9)\n\
         \x20   at main (src/main.ts:7:1)",
    )
}

fn test_results() -> TestResults {
    TestResults::new(vec![
        TestSuite::new(
            "parser",
            vec![
                TestCase::passed("parses empty input", 3.),
                TestCase::failed(
                    "rejects trailing comma",
                    12.,
                    TestFailure::new("assertion failed: left == right")
                        .with_diff("Err(TrailingComma)", "Ok(())"),
                ),
                TestCase::skipped("handles unicode escapes"),
                TestCase::passed("reports line numbers", 5.),
            ],
        ),
        TestSuite::new(
            "layout",
            vec![
                TestCase::passed("centers text", 1250.),
                TestCase::passed("wraps long lines", 8.),
                TestCase::passed("respects insets", 4.),
            ],
        ),
    ])
}

fn code_card(theme: &Theme) -> ArtifactCard {
    ArtifactCard::code(
        "src/main.rs",
        Language::Rust,
        "use std::collections::HashMap;\n\nfn main() {\n    let mut scores = HashMap::new();\n    scores.insert(\"Ada Lovelace\", 98);\n    println!(\"{scores:?}\");\n}\n",
    )
    .with_preview_height(theme.spacing.s8 * 8.)
}
fn table_card() -> ArtifactCard {
    ArtifactCard::table(
        "Quarterly scores",
        vec![
            TableColumn::new("name", "Name"),
            TableColumn::new("score", "Score"),
            TableColumn::new("team", "Team"),
        ],
        vec![
            TableRow::new(
                "1",
                vec!["Ada Lovelace".into(), "98".into(), "Analytical".into()],
            ),
            TableRow::new(
                "2",
                vec!["Grace Hopper".into(), "97".into(), "Compilers".into()],
            ),
            TableRow::new(
                "3",
                vec!["Alan Turing".into(), "95".into(), "Computation".into()],
            ),
            TableRow::new(
                "4",
                vec!["Edsger Dijkstra".into(), "94".into(), "Algorithms".into()],
            ),
        ],
    )
    .with_preview_height(200.)
}
fn markdown_card() -> ArtifactCard {
    ArtifactCard::markdown(
        "Release notes",
        "## v0.2.0\n\n- New **file tree** with change badges\n- Stack traces collapse internal frames\n- `VoiceSession` supports push-to-talk\n\nSee `docs/guide.md` for details.",
    )
    .with_preview_height(200.)
}

/// One placed child with an optional pinned keyboard-focus look for the states sheet.
struct Slot {
    widget: Box<dyn Widget>,
    rect: Rect,
    caption: &'static str,
    caption_at: Point,
    pin_focus: bool,
    reduced: bool,
    height: f32,
}

/// The artifacts screen, public so the film recorder can drive it.
pub struct Demo {
    id: WidgetId,
    bounds: Rect,
    slots: Vec<Slot>,
    focus: Option<usize>,
    states: bool,
    reduced_theme: Theme,
}

fn ctx_for<'a>(
    slot: &Slot,
    focused: bool,
    reduced: &'a Theme,
    host: &UiContext<'a>,
) -> UiContext<'a> {
    UiContext {
        theme: if slot.reduced { reduced } else { host.theme },
        focused: if (focused && host.focused.is_some()) || slot.pin_focus {
            Some(slot.widget.id())
        } else {
            None
        },
        focus_visible: host.focus_visible || slot.pin_focus,
        ..*host
    }
}

impl Demo {
    fn slot(widget: impl Widget + 'static, caption: &'static str, height: f32) -> Slot {
        Slot {
            widget: Box::new(widget),
            rect: Rect::ZERO,
            caption,
            caption_at: Point::default(),
            pin_focus: false,
            reduced: false,
            height,
        }
    }

    /// Builds the main screen, or the states sheet when `states` is true.
    pub fn new(theme: &Theme, states: bool) -> Self {
        let mut reduced_theme = theme.clone();
        reduced_theme.motion.reduced = true;
        let slots = if states {
            Self::states_slots()
        } else {
            vec![
                Self::slot(file_tree(), "FileTree", 0.),
                Self::slot(stack_trace(), "StackTrace", 0.),
                Self::slot(table_card(), "ArtifactCard · table", 0.),
                Self::slot(test_results(), "TestResults", 0.),
                Self::slot(code_card(theme), "ArtifactCard · code", 0.),
                Self::slot(voice(), "VoiceSession", 0.),
                Self::slot(PresencePanel::new(), "Agent presence", 232.),
                Self::slot(markdown_card(), "ArtifactCard · markdown", 0.),
            ]
        };
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            slots,
            focus: None,
            states,
            reduced_theme,
        }
    }

    fn states_slots() -> Vec<Slot> {
        let mut slots = vec![
            Self::slot(file_tree(), "FileTree · keyboard focus", 0.),
            Self::slot(stack_trace(), "StackTrace · keyboard focus", 0.),
            Self::slot(test_results(), "TestResults · keyboard focus", 0.),
            Self::slot(
                StatesSheet::orbs(false),
                "Orb · live (idle, listening, thinking, speaking)",
                96.,
            ),
            Self::slot(
                StatesSheet::orbs(true),
                "Orb · reduced motion (static glyph + label)",
                96.,
            ),
            Self::slot(
                StatesSheet::indicators(false),
                "ActivityIndicator · animated, active / stopped",
                130.,
            ),
            Self::slot(
                StatesSheet::indicators(true),
                "ActivityIndicator · reduced motion",
                130.,
            ),
            Self::slot(
                StatesSheet::avatars(AvatarSize::Md),
                "AgentAvatar · statuses and sizes",
                150.,
            ),
            Self::slot(muted_voice(), "VoiceSession · push-to-talk, muted", 0.),
            Self::slot(copied_card(), "ArtifactCard · keyboard focus", 0.),
        ];
        for i in [0, 1, 2, 8, 9] {
            slots[i].pin_focus = true;
        }
        for i in [4, 6] {
            slots[i].reduced = true;
        }
        slots
    }

    fn column_plan(&self) -> Vec<(usize, usize)> {
        // (slot index, column)
        if self.states {
            vec![
                (0, 0),
                (1, 0),
                (9, 0),
                (3, 1),
                (4, 1),
                (5, 1),
                (6, 1),
                (7, 1),
                (2, 2),
                (8, 2),
            ]
        } else {
            vec![
                (0, 0),
                (1, 0),
                (2, 0),
                (3, 1),
                (4, 1),
                (5, 2),
                (6, 2),
                (7, 2),
            ]
        }
    }
}

fn muted_voice() -> VoiceSession {
    let mut v = VoiceSession::new()
        .with_mode(TalkMode::PushToTalk)
        .with_muted(true);
    v.push_caption("Agent", "Mic is muted. Unmute to continue.");
    v.set_elapsed("07:42");
    v.set_agent_state(OrbState::Thinking);
    // Muting is part of the user flow; replay it through the public event path.
    v
}

fn copied_card() -> ArtifactCard {
    table_card().with_clipboard(MemoryClipboard::new())
}

/// Row of orbs for the main sheet and the states sheet.
struct StatesSheet {
    id: WidgetId,
    bounds: Rect,
    kind: Sheet,
    orbs: Vec<Orb>,
    indicators: Vec<(ActivityIndicator, Rect)>,
    avatars: Vec<(AgentAvatar, Rect)>,
}
#[derive(Clone, Copy, PartialEq)]
enum Sheet {
    Orbs,
    Indicators,
    Avatars,
}

impl StatesSheet {
    fn base(kind: Sheet) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            kind,
            orbs: Vec::new(),
            indicators: Vec::new(),
            avatars: Vec::new(),
        }
    }
    fn orbs(_reduced: bool) -> Self {
        let mut s = Self::base(Sheet::Orbs);
        for st in [
            OrbState::Idle,
            OrbState::Listening,
            OrbState::Thinking,
            OrbState::Speaking,
        ] {
            let mut o = Orb::new().with_state(st).with_size(OrbSize::Sm);
            o.set_level(0.7);
            s.orbs.push(o);
        }
        s
    }
    fn indicators(_reduced: bool) -> Self {
        let mut s = Self::base(Sheet::Indicators);
        for (style, label) in [
            (IndicatorStyle::Dots, "Thinking"),
            (IndicatorStyle::Bars, "Indexing"),
            (IndicatorStyle::Pulse, "Listening"),
            (IndicatorStyle::Ring, "Building"),
        ] {
            s.indicators.push((
                ActivityIndicator::new(style)
                    .with_label(label)
                    .with_animation(true),
                Rect::ZERO,
            ));
        }
        for (style, size) in [
            (IndicatorStyle::Dots, IndicatorSize::Sm),
            (IndicatorStyle::Bars, IndicatorSize::Md),
            (IndicatorStyle::Pulse, IndicatorSize::Lg),
            (IndicatorStyle::Ring, IndicatorSize::Lg),
        ] {
            let mut i = ActivityIndicator::new(style)
                .with_size(size)
                .with_label("Stopped");
            i.set_active(false);
            s.indicators.push((i, Rect::ZERO));
        }
        s
    }
    fn avatars(size: AvatarSize) -> Self {
        let mut s = Self::base(Sheet::Avatars);
        let states = [
            ActivityState::Idle,
            ActivityState::Queued,
            ActivityState::Working,
            ActivityState::NeedsInput,
            ActivityState::Done,
            ActivityState::Failed,
        ];
        for (i, st) in states.into_iter().enumerate() {
            let name = [
                "Ada Lovelace",
                "Grace Hopper",
                "Alan Turing",
                "Edsger Dijkstra",
                "Margaret Hamilton",
                "Linus Torvalds",
            ][i];
            s.avatars.push((
                AgentAvatar::new(name).with_size(size).with_status(st),
                Rect::ZERO,
            ));
        }
        for (i, size) in [AvatarSize::Sm, AvatarSize::Md, AvatarSize::Lg]
            .into_iter()
            .enumerate()
        {
            s.avatars.push((
                AgentAvatar::new(["agent-7", "planner", "reviewer"][i]).with_size(size),
                Rect::ZERO,
            ));
        }
        s
    }
}

impl Widget for StatesSheet {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(424., 140.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let s = ctx.theme.spacing;
        let mut node = LayoutNode::new(self.id, "StatesSheet", WidgetRole::Container, r);
        match self.kind {
            Sheet::Orbs => {
                let n = self.orbs.len() as f32;
                let w = r.width / n;
                for (i, o) in self.orbs.iter_mut().enumerate() {
                    let size = o.measure(Constraints::loose(r.size()), ctx);
                    let cell = Rect::new(r.x + w * i as f32, r.y, w, size.height.min(r.height));
                    node.children.push(o.layout(cell, ctx));
                }
            }
            Sheet::Indicators => {
                let cols = 2;
                let cw = r.width / cols as f32;
                let rows = self.indicators.len().div_ceil(cols);
                let rh = r.height / rows as f32;
                for (i, (ind, rect)) in self.indicators.iter_mut().enumerate() {
                    let (col, row) = (i % cols, i / cols);
                    *rect = Rect::new(
                        r.x + cw * col as f32,
                        r.y + rh * row as f32,
                        cw - s.s3,
                        rh.min(40.),
                    );
                    let sz = ind.measure(Constraints::loose(rect.size()), ctx);
                    *rect = Rect::new(
                        rect.x,
                        rect.center().y - sz.height * 0.5,
                        sz.width.min(rect.width),
                        sz.height,
                    );
                    node.children.push(ind.layout(*rect, ctx));
                }
            }
            Sheet::Avatars => {
                let gap = s.s3;
                let mut x = r.x;
                let mut y = r.y;
                for (i, (a, rect)) in self.avatars.iter_mut().enumerate() {
                    let sz = a.measure(Constraints::loose(r.size()), ctx);
                    if i == 6 {
                        x = r.x;
                        y = r.y + 80.;
                    }
                    *rect = Rect::new(x, y, sz.width, sz.height);
                    x += sz.width + gap;
                    node.children.push(a.layout(*rect, ctx));
                }
            }
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for o in &self.orbs {
            o.paint(c, ctx);
        }
        for (i, _) in &self.indicators {
            i.paint(c, ctx);
        }
        for (a, _) in &self.avatars {
            a.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = EventResponse::IGNORED;
        for o in &mut self.orbs {
            r = r.merge(o.handle_event(e, ctx));
        }
        for (i, _) in &mut self.indicators {
            r = r.merge(i.handle_event(e, ctx));
        }
        r
    }
}

/// Compact presence sheet used on the main page: orbs, indicators and avatars together.
struct PresencePanel {
    orbs: StatesSheet,
    indicators: StatesSheet,
    avatars: StatesSheet,
    id: WidgetId,
    bounds: Rect,
}
impl PresencePanel {
    fn new() -> Self {
        let mut indicators = StatesSheet::base(Sheet::Indicators);
        indicators.indicators = StatesSheet::indicators(false)
            .indicators
            .into_iter()
            .take(4)
            .collect();
        let mut avatars = StatesSheet::avatars(AvatarSize::Md);
        avatars.avatars.truncate(6);
        Self {
            orbs: StatesSheet::orbs(false),
            indicators,
            avatars,
            id: WidgetId::next(),
            bounds: Rect::ZERO,
        }
    }
}
impl Widget for PresencePanel {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(424., 232.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut node = LayoutNode::new(self.id, "PresencePanel", WidgetRole::Container, r);
        let orb_h = 92.;
        let ind_h = 56.;
        let rows = [
            (&mut self.orbs, Rect::new(r.x, r.y, r.width, orb_h)),
            (
                &mut self.indicators,
                Rect::new(r.x, r.y + orb_h + 12., r.width, ind_h),
            ),
            (
                &mut self.avatars,
                Rect::new(r.x, r.y + orb_h + ind_h + 24., r.width, 48.),
            ),
        ];
        for (sheet, rect) in rows {
            node.children.push(sheet.layout(rect, ctx));
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.orbs.paint(c, ctx);
        self.indicators.paint(c, ctx);
        self.avatars.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.orbs
            .handle_event(e, ctx)
            .merge(self.indicators.handle_event(e, ctx))
    }
}

impl Widget for Demo {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(1312., if self.states { 1220. } else { 1010. }))
    }
    fn layout(&mut self, bounds: Rect, host: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let s = host.theme.spacing;
        let gap = s.s5;
        let col_w = (bounds.width - gap * 2.) / 3.;
        let caption_h = s.s5 + s.s1;
        let mut ys = [bounds.y; 3];
        let mut children = Vec::new();
        for (idx, col) in self.column_plan() {
            let ctx = ctx_for(
                &self.slots[idx],
                self.focus == Some(idx),
                &self.reduced_theme,
                host,
            );
            let x = bounds.x + (col_w + gap) * col as f32;
            let slot = &mut self.slots[idx];
            // Use the initial measured height as the viewport. Expanding a
            // tree or stack trace then scrolls within its own panel.
            let h = if slot.height > 0. {
                slot.height
            } else if slot.rect.width == col_w && slot.rect.height > 0. {
                slot.rect.height
            } else {
                slot.widget
                    .measure(Constraints::loose(Size::new(col_w, bounds.height)), &ctx)
                    .height
            };
            slot.caption_at = Point::new(x, ys[col]);
            slot.rect = Rect::new(x, ys[col] + caption_h, col_w, h);
            let rect = slot.rect;
            children.push(slot.widget.layout(rect, &ctx));
            ys[col] += caption_h + h + gap;
        }
        LayoutNode::new(self.id, "AgentArtifactsDemo", WidgetRole::Container, bounds)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, host: &UiContext<'_>) {
        let t = host.theme;
        for (i, slot) in self.slots.iter().enumerate() {
            let ctx = ctx_for(
                &self.slots[i],
                self.focus == Some(i),
                &self.reduced_theme,
                host,
            );
            c.draw_text(
                slot.caption,
                Point::new(slot.caption_at.x + t.spacing.s1, slot.caption_at.y),
                t.type_scale.label,
                FontWeight::Medium,
                t.palette.muted,
            );
            slot.widget.paint(c, &ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, host: &UiContext<'_>) -> EventResponse {
        let pos = match e {
            Event::PointerMove(p) => Some(*p),
            Event::PointerDown { pos, .. }
            | Event::PointerUp { pos, .. }
            | Event::Scroll { pos, .. } => Some(*pos),
            _ => None,
        };
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            let n = self.slots.len();
            let order: Vec<usize> = self.column_plan().into_iter().map(|(i, _)| i).collect();
            let current = self.focus.and_then(|f| order.iter().position(|i| *i == f));
            let next = match (current, modifiers.shift) {
                (None, false) => 0,
                (None, true) => n - 1,
                (Some(c), false) => (c + 1) % order.len(),
                (Some(c), true) => (c + order.len() - 1) % order.len(),
            };
            self.focus = order.get(next).copied();
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let broadcast = matches!(
            e,
            Event::Tick { .. } | Event::FocusLost | Event::FocusGained | Event::Resize(_)
        );
        if broadcast {
            let mut r = EventResponse::IGNORED;
            for i in 0..self.slots.len() {
                let ctx = ctx_for(
                    &self.slots[i],
                    self.focus == Some(i),
                    &self.reduced_theme,
                    host,
                );
                r = r.merge(self.slots[i].widget.handle_event(e, &ctx));
            }
            return r;
        }
        let target = match pos {
            Some(p) => self.slots.iter().position(|s| s.rect.contains(p)),
            None => self.focus,
        };
        if matches!(e, Event::PointerMove(_)) {
            // Hover must clear in the slots the pointer just left.
            let mut r = EventResponse::IGNORED;
            for i in 0..self.slots.len() {
                let ctx = ctx_for(
                    &self.slots[i],
                    self.focus == Some(i),
                    &self.reduced_theme,
                    host,
                );
                let outside = Event::PointerMove(Point::new(-1., -1.));
                let ev = if Some(i) == target { e } else { &outside };
                r = r.merge(self.slots[i].widget.handle_event(ev, &ctx));
            }
            return r;
        }
        let Some(i) = target else {
            if matches!(e, Event::PointerDown { .. }) {
                self.focus = None;
                return EventResponse {
                    release_focus: true,
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            return EventResponse::IGNORED;
        };
        let ctx = ctx_for(
            &self.slots[i],
            self.focus == Some(i),
            &self.reduced_theme,
            host,
        );
        let mut r = self.slots[i].widget.handle_event(e, &ctx);
        if r.request_focus {
            self.focus = Some(i);
        } else if matches!(e, Event::PointerDown { .. }) && !r.handled {
            self.focus = None;
        }
        if r.release_focus && !r.request_focus {
            self.focus = None;
        }
        // Slot focus is tracked here; the host only needs to know that something is focused.
        r.request_focus = self.focus.is_some() && (r.request_focus || r.handled);
        r.release_focus = self.focus.is_none() && r.release_focus;
        r
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        host: &UiContext<'_>,
    ) -> EventResponse {
        for i in 0..self.slots.len() {
            let ctx = ctx_for(
                &self.slots[i],
                self.focus == Some(i),
                &self.reduced_theme,
                host,
            );
            let r = self.slots[i]
                .widget
                .handle_accessibility_action(target, action, &ctx);
            if r.handled || r.needs_repaint || r.request_focus {
                if r.request_focus {
                    self.focus = Some(i);
                }
                return r;
            }
        }
        EventResponse::IGNORED
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let states = args.iter().any(|a| a == "--states");
    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let out = args
            .get(pos + 1)
            .map(String::as_str)
            .unwrap_or(".private/evidence/agent-artifacts.png");
        let app = Demo::new(&theme, states);
        let (w, h) = if states { (1360, 1110) } else { (1360, 1060) };
        let mut host = HeadlessHost::new(app, theme.clone(), w, h, 2.0, false);
        let findings = host.audit();
        assert!(findings.is_empty(), "probe audit failed: {findings:#?}");
        if let Err(err) = host.render_to_png(out) {
            eprintln!("Failed to save snapshot: {err}");
            std::process::exit(1);
        }
        println!("Saved audited 2x snapshot to {out}");
        return;
    }
    let config = WindowConfig::desktop("Agent artifacts — rusty-gui", 1360, 1060, theme.clone());
    if let Err(err) = run_window(config, Demo::new(&theme, states)) {
        eprintln!("{err}");
    }
}

#[test]
fn initial_file_tree_and_test_results_are_fully_visible() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        let mut host = HeadlessHost::new(Demo::new(&theme, false), theme, 1360, 1060, 2., false);
        let root = host.layout();
        for (kind, last) in [
            ("FileTree", "README.md"),
            ("TestResults", "respects insets"),
        ] {
            let panel = root.children.iter().find(|a| a.label == kind).unwrap();
            let child = panel.children.last().unwrap();
            assert!(
                child.label.starts_with(last),
                "last visible in {kind} is {}",
                child.label
            );
            assert!(child.bounds.bottom() <= panel.bounds.bottom());
        }
        assert!(host.audit().is_empty());
    }
}

#[test]
fn expanding_a_directory_keeps_the_next_demo_card_in_place() {
    let theme = Theme::default_light();
    let mut host = HeadlessHost::new(Demo::new(&theme, false), theme, 1360, 1060, 2., false);
    let root = host.layout();
    let tree = &root.children[0];
    let tests = tree.children.iter().find(|a| a.label == "tests").unwrap();
    assert!(
        host.perform_accessibility_action(tests.id, &AccessAction::Expand)
            .handled
    );
    assert_eq!(host.layout().children[1].bounds, root.children[1].bounds);
    assert!(host.audit().is_empty());
}
