//! `BalancedGrid` showcase: a keyed grid of session tiles in balanced rows.
//!
//! Each tile is an ordinary widget (card chrome, a `StatusPill`, and a composer `TextBox`), so
//! the grid routes pointer, keyboard, text and IME input to whichever tile is focused.
//!
//! - Live window (`Shuffle` reorders tiles without rebuilding them; `Add` / `Remove` change the
//!   count and the rows rebalance): `./scripts/dev.sh preview balanced_grid`
//! - Headless 2x snapshots:
//!   `./scripts/dev.sh snapshot balanced_grid -- --snapshot .private/evidence/balanced-grid-dark.png`
//!   `./scripts/dev.sh snapshot balanced_grid -- --snapshot .private/evidence/balanced-grid-light.png --light`
//!   Options: `--count <n>` tiles (default 5), `--size <w>x<h>` (default 1280x800),
//!   `--compact` touch sizing, `--focus <n>` keyboard-focus tile `n`.

use std::env;
use std::process;

use rusty_gui::font::{self, FontWeight};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::{WindowConfig, data_color, run_window};

const SESSIONS: [(&str, &str, ActivityState, &str); 12] = [
    (
        "Refactor layout engine",
        "Engine",
        ActivityState::Working,
        "Splitting the grid solver into pure geometry and a keyed widget.",
    ),
    (
        "Audit contrast tokens",
        "Design",
        ActivityState::NeedsInput,
        "Two muted pairs sit at 4.4:1 in light mode. Raise step 11?",
    ),
    (
        "Release notes",
        "Docs",
        ActivityState::Done,
        "Drafted the changelog and linked every merged change.",
    ),
    (
        "Flaky window test",
        "Platform",
        ActivityState::Failed,
        "Resize event arrives before the first layout on Linux.",
    ),
    (
        "Terminal scrollback",
        "Engine",
        ActivityState::Queued,
        "Waiting for the renderer change to land first.",
    ),
    (
        "Onboarding copy",
        "Docs",
        ActivityState::Idle,
        "Ready for a pass on the quick-start guide.",
    ),
    (
        "Keyboard shortcuts",
        "Design",
        ActivityState::Working,
        "Mapping every command to a discoverable chord.",
    ),
    (
        "PNG encoder speed",
        "Engine",
        ActivityState::Done,
        "Row filters now chosen per scanline; 31% smaller output.",
    ),
    (
        "IME candidate window",
        "Platform",
        ActivityState::Working,
        "Anchoring the candidate list to the caret rect.",
    ),
    (
        "Theme presets",
        "Design",
        ActivityState::Idle,
        "Eight presets pass the contrast suite in both modes.",
    ),
    (
        "Crash report triage",
        "Platform",
        ActivityState::NeedsInput,
        "Need a decision on the symbol upload format.",
    ),
    (
        "Accessibility tree",
        "Engine",
        ActivityState::Queued,
        "Next after the focus-order rewrite.",
    ),
];

fn project_slot(project: &str) -> usize {
    match project {
        "Engine" => 0,
        "Design" => 4,
        "Docs" => 2,
        _ => 6,
    }
}

/// One session tile: card chrome, title, project, status pill, summary and a composer.
struct SessionTile {
    id: WidgetId,
    title: &'static str,
    project: &'static str,
    summary: &'static str,
    pill: StatusPill,
    composer: TextBox,
    bounds: Rect,
    pill_rect: Rect,
    hovered: bool,
}

impl SessionTile {
    fn new(index: usize) -> Self {
        let (title, project, state, summary) = SESSIONS[index % SESSIONS.len()];
        Self {
            id: WidgetId::next(),
            title,
            project,
            summary,
            pill: StatusPill::new(state),
            composer: TextBox::new()
                .with_label("composer")
                .with_placeholder("Message this session"),
            bounds: Rect::ZERO,
            pill_rect: Rect::ZERO,
            hovered: false,
        }
    }

    fn inner(&self, ctx: &UiContext<'_>) -> Rect {
        let s = ctx.theme.spacing.s4;
        self.bounds.inset(Insets::all(s))
    }

    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        if ctx.is_focused(self.id) {
            UiContext {
                focused: Some(self.composer.id()),
                ..*ctx
            }
        } else {
            *ctx
        }
    }

    /// Draws one line, ending in an ellipsis when it does not fit.
    fn text(c: &mut Canvas<'_>, r: Rect, s: &str, size: f32, weight: FontWeight, ink: Color) {
        let mut line = s.to_string();
        if font::measure_text(&line, size, weight).width > r.width {
            let mut chars: Vec<char> = s.chars().collect();
            while !chars.is_empty() {
                chars.pop();
                let trimmed: String = chars.iter().collect();
                line = format!("{}\u{2026}", trimmed.trim_end());
                if font::measure_text(&line, size, weight).width <= r.width {
                    break;
                }
            }
        }
        let s = line.as_str();
        let m = font::measure_text(s, size, weight);
        c.push_clip(r);
        c.draw_text(
            s,
            Point::new(r.x, r.y + (r.height - m.height) * 0.5),
            size,
            weight,
            ink,
        );
        c.pop_clip();
    }
}

impl Widget for SessionTile {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let inner = self.inner(ctx);
        let pill = self.pill.measure(Constraints::loose(inner.size()), ctx);
        self.pill_rect = Rect::new(inner.right() - pill.width, inner.y, pill.width, pill.height);
        let h = ctx.control_height();
        let composer = Rect::new(inner.x, inner.bottom() - h, inner.width, h);
        let child = self.child_ctx(ctx);
        let pill_node = self.pill.layout(self.pill_rect, &child);
        let composer_node = self.composer.layout(composer, &child);
        LayoutNode::new(self.id, "SessionTile", WidgetRole::Surface, r)
            .with_children(vec![pill_node, composer_node])
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.bounds;
        let radius = CornerRadii::all(t.radii.xl);
        c.draw_elevation_shadow(r, radius, 1, t.mode);
        c.fill_rounded_rect(r, radius, p.surface);
        // Project colour along the top edge, following the card's corners.
        c.push_clip(Rect::new(r.x, r.y, r.width, s.s1 - t.focus_width * 0.5));
        c.fill_rounded_rect(r, radius, data_color(t, project_slot(self.project)));
        c.pop_clip();
        let border = if self.hovered {
            p.border_strong
        } else {
            p.border
        };
        c.stroke_rounded_rect(r, radius, t.focus_width * 0.5, border);

        let inner = self.inner(ctx);
        let title_w = (self.pill_rect.x - inner.x - s.s2).max(0.0);
        let line = t.type_scale.copy_lg + s.s1_5;
        Self::text(
            c,
            Rect::new(inner.x, inner.y, title_w, self.pill_rect.height),
            self.title,
            t.type_scale.copy_lg,
            FontWeight::SemiBold,
            p.text,
        );
        let project_y = self.pill_rect.bottom() + s.s1;
        Self::text(
            c,
            Rect::new(inner.x, project_y, inner.width, line),
            self.project,
            t.type_scale.label,
            FontWeight::Medium,
            p.muted,
        );
        let summary_y = project_y + line + s.s2;
        let composer_top = inner.bottom() - ctx.control_height() - s.s3;
        if composer_top - summary_y >= line {
            Self::text(
                c,
                Rect::new(inner.x, summary_y, inner.width, line),
                self.summary,
                t.type_scale.copy,
                FontWeight::Regular,
                p.muted,
            );
        }
        let child = self.child_ctx(ctx);
        self.pill.paint(c, &child);
        self.composer.paint(c, &child);
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let child = self.child_ctx(ctx);
        match *e {
            Event::PointerMove(pos) => {
                let was = self.hovered;
                self.hovered = self.bounds.contains_half_open(pos);
                let r = self.composer.handle_event(e, &child);
                return r.merge(EventResponse {
                    needs_repaint: was != self.hovered,
                    ..EventResponse::IGNORED
                });
            }
            Event::PointerDown { .. } => {
                // A press anywhere on the tile focuses its composer.
                let focused = UiContext {
                    focused: Some(self.composer.id()),
                    ..*ctx
                };
                let r = self.composer.handle_event(e, &focused);
                return r.merge(EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                });
            }
            Event::FocusLost => {
                self.hovered = false;
            }
            _ => {}
        }
        self.composer.handle_event(e, &child)
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.composer.ime_cursor_rect(&self.child_ctx(ctx))
    }
}

/// Header with the count and actions above the grid.
struct ChatsScreen {
    id: WidgetId,
    bounds: Rect,
    header: Rect,
    add: Button,
    remove: Button,
    shuffle: Button,
    grid: BalancedGrid,
    next: usize,
    focus: Option<usize>,
}

impl ChatsScreen {
    fn new(count: usize) -> Self {
        let mut grid = BalancedGrid::new();
        for i in 0..count {
            grid.insert(format!("session-{i}"), Box::new(SessionTile::new(i)));
        }
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            header: Rect::ZERO,
            add: Button::new("New session").with_variant(ButtonVariant::Primary),
            remove: Button::new("Remove").with_variant(ButtonVariant::Secondary),
            shuffle: Button::new("Shuffle").with_variant(ButtonVariant::Secondary),
            grid,
            next: count,
            focus: None,
        }
    }

    fn children(&mut self) -> [&mut dyn Widget; 4] {
        [
            &mut self.shuffle,
            &mut self.remove,
            &mut self.add,
            &mut self.grid,
        ]
    }

    fn child_ids(&self) -> [WidgetId; 4] {
        [
            self.shuffle.id(),
            self.remove.id(),
            self.add.id(),
            self.grid.id(),
        ]
    }

    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        if ctx.is_focused(self.id) {
            UiContext {
                focused: self.focus.map(|i| self.child_ids()[i]),
                ..*ctx
            }
        } else {
            *ctx
        }
    }

    fn apply_actions(&mut self) {
        if self.add.was_clicked() {
            self.grid.insert(
                format!("session-{}", self.next),
                Box::new(SessionTile::new(self.next)),
            );
            self.next += 1;
        }
        if self.remove.was_clicked() {
            let key = self
                .grid
                .focused_key()
                .map(str::to_string)
                .or_else(|| self.grid.keys().last().map(|k| k.to_string()));
            if let Some(key) = key {
                self.grid.remove(&key);
            }
        }
        if self.shuffle.was_clicked() {
            let mut keys: Vec<String> = self.grid.keys().iter().map(|k| k.to_string()).collect();
            keys.rotate_left(1);
            self.grid.reorder(&keys);
        }
    }
}

impl Widget for ChatsScreen {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let gap = if ctx.compact {
            t.spacing.touch_gap
        } else {
            t.spacing.s2
        };
        let h = ctx.control_height();
        self.header = Rect::new(r.x, r.y, r.width, h);
        let child = self.child_ctx(ctx);
        let sizes: Vec<Size> = [&self.add, &self.remove, &self.shuffle]
            .iter()
            .map(|b| b.measure(Constraints::loose(Size::new(r.width, h)), &child))
            .collect();
        let actions: f32 = sizes.iter().map(|s| s.width).sum::<f32>() + gap * 2.0;
        let title = font::measure_text(
            "Sessions 99 open",
            t.type_scale.heading,
            FontWeight::SemiBold,
        );
        // Narrow windows put the actions on their own row under the title.
        let stacked = title.width + t.spacing.s4 + actions > r.width;
        let row_y = if stacked { r.y + h + gap } else { r.y };
        let mut x = r.right();
        let mut nodes = Vec::new();
        for (b, size) in [&mut self.add, &mut self.remove, &mut self.shuffle]
            .into_iter()
            .zip(sizes)
        {
            x -= size.width;
            nodes.push(b.layout(Rect::new(x, row_y, size.width, h), &child));
            x -= gap;
        }
        let top = row_y + h + t.spacing.s4;
        let grid = Rect::new(r.x, top, r.width, (r.bottom() - top).max(0.0));
        nodes.push(self.grid.layout(grid, &child));
        LayoutNode::new(self.id, "ChatsScreen", WidgetRole::Container, r).with_children(nodes)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let title = "Sessions";
        let m = font::measure_text(title, t.type_scale.heading, FontWeight::SemiBold);
        let y = self.header.y + (self.header.height - m.height) * 0.5;
        c.draw_text(
            title,
            Point::new(self.header.x, y),
            t.type_scale.heading,
            FontWeight::SemiBold,
            t.palette.text,
        );
        let count = format!("{} open", self.grid.len());
        let cm = font::measure_text(&count, t.type_scale.label, FontWeight::Medium);
        c.draw_text(
            &count,
            Point::new(
                self.header.x + m.width + t.spacing.s3,
                self.header.y + (self.header.height - cm.height) * 0.5,
            ),
            t.type_scale.label,
            FontWeight::Medium,
            t.palette.muted,
        );
        let child = self.child_ctx(ctx);
        self.shuffle.paint(c, &child);
        self.remove.paint(c, &child);
        self.add.paint(c, &child);
        self.grid.paint(c, &child);
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let ids = self.child_ids();
        let pos = match *e {
            Event::PointerMove(p)
            | Event::PointerDown { pos: p, .. }
            | Event::PointerUp { pos: p, .. }
            | Event::Scroll { pos: p, .. }
            | Event::MultiClick { pos: p, .. } => Some(p),
            _ => None,
        };
        let mut result = EventResponse::IGNORED;
        let broadcast = pos.is_some() || matches!(e, Event::FocusLost | Event::Tick { .. });
        if broadcast {
            let focus = self.focus;
            for (i, id) in ids.into_iter().enumerate() {
                let c = UiContext {
                    focused: if ctx.is_focused(self.id) && focus == Some(i) {
                        Some(id)
                    } else {
                        None
                    },
                    ..*ctx
                };
                let r = self.children()[i].handle_event(e, &c);
                if r.request_focus {
                    self.focus = Some(i);
                }
                result = result.merge(r);
            }
        } else if let Some(i) = self.focus.filter(|_| ctx.is_focused(self.id)) {
            let c = UiContext {
                focused: Some(ids[i]),
                ..*ctx
            };
            result = self.children()[i].handle_event(e, &c);
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = *e
        {
            if !result.handled {
                let next = match (self.focus, modifiers.shift) {
                    (None, false) => Some(0),
                    (None, true) => Some(3),
                    (Some(i), false) => (i < 3).then_some(i + 1),
                    (Some(i), true) => i.checked_sub(1),
                };
                self.focus = next;
                if let Some(i) = next {
                    // Entering the grid lands on its first (or last) tile.
                    let c = UiContext {
                        focused: None,
                        ..*ctx
                    };
                    let r = if i == 3 {
                        self.grid.handle_event(e, &c)
                    } else {
                        EventResponse::IGNORED
                    };
                    result = r.merge(EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    });
                }
            }
        }
        self.apply_actions();
        result
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.grid.ime_cursor_rect(&self.child_ctx(ctx))
    }
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let count = arg_value(&args, "--count")
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let (w, h) = arg_value(&args, "--size")
        .and_then(|v| v.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((1280, 800));
    let compact = args.iter().any(|a| a == "--compact");

    if let Some(out) = arg_value(&args, "--snapshot") {
        let mut host = HeadlessHost::new(ChatsScreen::new(count), theme, w, h, 2.0, compact);
        if let Some(n) = arg_value(&args, "--focus").and_then(|v| v.parse::<usize>().ok()) {
            host.widget.focus = Some(3);
            host.widget.grid.focus_key(&format!("session-{n}"));
            host.focused = Some(host.widget.id());
        }
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("probe findings: {findings:#?}");
            process::exit(1);
        }
        if let Err(err) = host.render_to_png(out) {
            eprintln!("failed to write snapshot: {err}");
            process::exit(1);
        }
        println!("wrote {out}");
        return;
    }

    let config = WindowConfig::desktop("rusty-gui BalancedGrid", w, h, theme);
    if let Err(err) = run_window(config, ChatsScreen::new(count)) {
        eprintln!("{err}");
        process::exit(1);
    }
}
