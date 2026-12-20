//! Interactive agent runs. Try `--variant controls --compact --light` or
//! `--variant merge --snapshot .private/evidence/agent-runs.png`.
//! Step advances the simulation by one second and leaves it paused.
//! Start with `--variant merge` to inspect the results before replaying.
use rusty_gui::{platform::headless::HeadlessHost, *};

const SECOND: f32 = 1_000.;
const CARD: usize = 4;

struct Arrangement {
    title: Rect,
    commands: [Rect; 3],
    tabs: Rect,
    columns: usize,
    card: Rect,
}

/// A single retained run list. The gallery owns the surrounding scrolling viewport.
pub(crate) struct AgentRunsShowcase {
    id: WidgetId,
    title: PageHeader,
    play: Checkbox,
    step: Button,
    replay: Button,
    tabs: Tabs,
    columns: usize,
    pub(crate) card: AgentRuns,
    demo: AgentRunsDemo,
    paused: bool,
    reduced: bool,
    stop: usize,
    standalone: bool,
}

impl AgentRunsShowcase {
    pub(crate) fn new() -> Self {
        let demo = AgentRunsDemo::default();
        let mut card = AgentRuns::new(demo.runs().to_vec());
        card.set_summary(demo.summary());
        Self {
            id: WidgetId::next(),
            title: PageHeader::new("Agent runs"),
            play: Checkbox::new("Play"),
            step: Button::new("Step"),
            replay: Button::new("Replay"),
            tabs: Tabs::new(
                AgentRunsVariant::ALL
                    .into_iter()
                    .map(|v| TabItem::new(v.label(), v.label()))
                    .collect(),
            )
            .with_label("Run display")
            .with_selected(card.variant().label()),
            columns: AgentRunsVariant::ALL.len(),
            card,
            demo,
            paused: false,
            reduced: false,
            stop: 0,
            standalone: false,
        }
    }

    pub(crate) fn standalone(variant: AgentRunsVariant) -> Self {
        let mut view = Self::new();
        view.standalone = true;
        view.card.set_variant(variant);
        view.tabs = view.tabs.with_selected(variant.label());
        if variant == AgentRunsVariant::Merge {
            view.demo.advance(f32::MAX);
            view.publish();
        }
        view
    }

    fn publish(&mut self) {
        self.card.set_runs(self.demo.runs().to_vec());
        let mut summary = self.demo.summary().to_owned();
        if self.demo.finished() {
            if !summary.ends_with('.') {
                summary.push('.');
            }
            for run in self.demo.runs() {
                if run.status == AgentRunStatus::Completed && !run.result.is_empty() {
                    summary.push(' ');
                    summary.push_str(&run.result);
                }
            }
        }
        self.card.set_summary(summary);
        let idle = !self.demo.is_active();
        if idle {
            self.play.set_checked(false);
            self.play.set_disabled(true);
            self.step.set_disabled(true);
            if self.stop < 2 {
                self.stop = 2;
            }
        } else if self.play.is_disabled() {
            self.play.set_disabled(false);
            self.step.set_disabled(false);
        }
    }

    fn arrange(&self, origin: Point, available: f32, ctx: &UiContext<'_>) -> Arrangement {
        let t = ctx.theme;
        let s = t.spacing;
        let width = available.min(s.s8 * 24.);
        let x = origin.x + (available - width) * 0.5;
        let gap = s.touch_gap.max(s.s2);
        let free = Constraints::loose(Size::new(width, f32::INFINITY));
        let mut widths = [&self.play as &dyn Widget, &self.step, &self.replay]
            .map(|w| w.measure(free, ctx).width);
        let row = widths.iter().sum::<f32>() + 2. * gap;
        let h = ctx.control_height();
        let heading = self.title.measure(free, ctx).height;
        let title_width =
            font::measure_text("Agent runs", t.type_scale.display, FontWeight::SemiBold).width;
        let wrap = title_width + s.s6 + row > width;
        let title = Rect::new(
            x,
            origin.y,
            if wrap { width } else { width - row - s.s6 },
            if wrap { heading } else { heading.max(h) },
        );
        let y = if wrap {
            title.bottom() + s.s3
        } else {
            title.center().y - h * 0.5
        };
        let mut left = if wrap { x } else { x + width - row };
        if wrap {
            for w in &mut widths {
                *w += (width - row) / 3.;
            }
        }
        let commands = widths.map(|w| {
            let rect = Rect::new(left, y, w, h);
            left = rect.right() + gap;
            rect
        });
        let tab_gap = if ctx.compact { s.touch_gap } else { s.s1 };
        let size = if ctx.compact {
            t.type_scale.copy_lg
        } else {
            t.type_scale.copy
        };
        let minimum = AgentRunsVariant::ALL
            .iter()
            .map(|v| font::measure_text(v.label(), size, FontWeight::Medium).width + s.s4)
            .fold(h, f32::max);
        let columns = [6, 3, 2]
            .into_iter()
            .find(|&n| (minimum + tab_gap) * n as f32 <= width + tab_gap)
            .unwrap_or(1);
        let rows = AgentRunsVariant::ALL.len().div_ceil(columns) as f32;
        let tabs = Rect::new(
            x,
            title.bottom().max(y + h) + s.s4,
            width,
            rows * h + (rows - 1.) * tab_gap,
        );
        let card = Rect::new(
            x,
            tabs.bottom() + s.s5,
            width,
            self.card.measure(free, ctx).height,
        );
        Arrangement {
            title,
            commands,
            tabs,
            columns,
            card,
        }
    }

    fn controls(&mut self) -> [&mut dyn Widget; 5] {
        [
            &mut self.play,
            &mut self.step,
            &mut self.replay,
            &mut self.tabs,
            &mut self.card,
        ]
    }

    fn child_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let ids = [
            self.play.id(),
            self.step.id(),
            self.replay.id(),
            self.tabs.id(),
            self.card.id(),
        ];
        UiContext {
            focused: ctx.is_focused(self.id).then_some(ids[self.stop]),
            ..*ctx
        }
    }

    // Both the assistive and native input paths consume the same actions. The
    // card gets fresh data only when a visible value (including seconds) changes.
    fn update(
        &mut self,
        was_playing: bool,
        elapsed: Option<f32>,
        ctx: &UiContext<'_>,
        mut response: EventResponse,
    ) -> EventResponse {
        let mut changed = false;
        let mut start = false;
        if ctx.theme.motion.reduced && !self.reduced && was_playing {
            self.play.set_checked(false);
            response.needs_repaint = true;
        }
        self.reduced = ctx.theme.motion.reduced;
        if self.play.is_checked() != was_playing {
            self.paused = !self.play.is_checked();
        }
        if self.tabs.take_changed() {
            if let Some(v) = AgentRunsVariant::ALL
                .into_iter()
                .find(|v| Some(v.label()) == self.tabs.selected())
            {
                self.card.set_variant(v);
                start = true;
            }
        }
        if self.replay.was_clicked() {
            self.demo = AgentRunsDemo::default();
            self.paused = false;
            changed = true;
            start = true;
        }
        if self.step.was_clicked() {
            self.paused = true;
            self.play.set_checked(false);
            changed |= self.demo.advance(SECOND);
        }
        if let Some((id, action)) = self.card.take_action() {
            changed |= self.demo.apply(&id, action);
            start = true;
        }
        if start && !self.paused && !ctx.theme.motion.reduced && self.demo.is_active() {
            self.play.set_checked(true);
        }
        if let Some(dt) = elapsed {
            if self.play.is_checked() {
                changed |= self.demo.advance(dt);
            }
        }
        if changed {
            self.publish();
            response.needs_repaint = true;
        }
        response.request_tick |= self.play.is_checked();
        response
    }
}

impl Widget for AgentRunsShowcase {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = c.max_width.min(ctx.theme.spacing.s8 * 24.);
        let a = self.arrange(Point::ZERO, width, ctx);
        c.constrain(Size::new(width, a.card.bottom()))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let ctx = &self.child_context(ctx);
        let a = self.arrange(Point::new(r.x, r.y), r.width, ctx);
        if a.columns != self.columns {
            // Retain the selected tab, child IDs, and focus across breakpoints.
            self.tabs =
                std::mem::replace(&mut self.tabs, Tabs::new(Vec::new())).with_columns(a.columns);
            self.columns = a.columns;
        }
        let mut picker = self.tabs.layout(a.tabs, ctx);
        for tab in &mut picker.children {
            if let Some(s) = &mut tab.semantics {
                s.name = Some(format!("{} view", tab.label));
            }
        }
        let mut step = self.step.layout(a.commands[1], ctx);
        if let Some(s) = &mut step.semantics {
            s.description = Some("Pause and advance one second".into());
        }
        LayoutNode::new(self.id, "Agent runs", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Group).named("Agent runs"))
            .with_children(vec![
                self.title.layout(a.title, ctx),
                self.play.layout(a.commands[0], ctx),
                step,
                self.replay.layout(a.commands[2], ctx),
                picker,
                self.card.layout(a.card, ctx),
            ])
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let ctx = &self.child_context(ctx);
        self.title.paint(c, ctx);
        self.play.paint(c, ctx);
        self.step.paint(c, ctx);
        self.replay.paint(c, ctx);
        self.tabs.paint(c, ctx);
        self.card.paint(c, ctx);
    }

    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let was_playing = self.play.is_checked();
        let child = self.child_context(ctx);
        let mut response = EventResponse::IGNORED;
        let mut stop = self.stop;
        for (index, w) in self.controls().into_iter().enumerate() {
            response = w.handle_accessibility_action(id, action, &child);
            if response.request_focus {
                stop = index;
            }
            if response.handled || response.request_focus {
                break;
            }
        }
        self.stop = stop;
        self.update(was_playing, None, ctx, response)
    }

    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let was_playing = self.play.is_checked();
        let child = self.child_context(ctx);
        let mut response = EventResponse::IGNORED;
        let mut stop = self.stop;
        for (index, w) in self.controls().into_iter().enumerate() {
            let result = w.handle_event(e, &child);
            if result.request_focus {
                stop = index;
            }
            response = response.merge(result);
        }
        self.stop = stop;
        if response.request_focus {
            response.release_focus = false;
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            let focused = ctx.is_focused(self.id);
            if !response.handled && (focused || self.standalone) {
                let first = if self.play.is_disabled() { 2 } else { 0 };
                let next = if !focused {
                    Some(if modifiers.shift { CARD } else { first })
                } else if modifiers.shift {
                    (stop > first).then(|| stop - 1)
                } else {
                    (stop < CARD).then_some(stop + 1)
                };
                if let Some(index) = next.or_else(|| {
                    self.standalone
                        .then_some(if modifiers.shift { CARD } else { first })
                }) {
                    self.stop = index;
                    response = response.merge(EventResponse::HANDLED_REPAINT);
                    response.request_focus = true;
                    let child = self.child_context(&UiContext {
                        focused: Some(self.id),
                        ..*ctx
                    });
                    response = response
                        .merge(self.controls()[index].handle_event(&Event::FocusGained, &child));
                }
            }
        }
        let dt = if let Event::Tick { dt_ms } = e {
            Some(*dt_ms)
        } else {
            None
        };
        self.update(was_playing, dt, ctx, response)
    }
}

#[allow(dead_code)] // Included by the desktop and web galleries and integration tests.
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut theme = Theme::default_dark();
    let mut snapshot = None;
    let mut compact = false;
    let mut variant = AgentRunsVariant::LiveStatus;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            "--variant" => {
                let name = args
                    .next()
                    .ok_or("Missing run display mode")?
                    .to_ascii_lowercase()
                    .replace(['-', '_'], " ");
                variant = AgentRunsVariant::ALL
                    .into_iter()
                    .find(|v| {
                        v.label().eq_ignore_ascii_case(&name)
                            || (*v == AgentRunsVariant::LiveStatus
                                && matches!(name.as_str(), "live" | "livestatus"))
                    })
                    .ok_or("Choose live-status, expand, details, controls, progress or merge")?;
            }
            _ => return Err(format!("Unknown argument {arg}")),
        }
    }
    let view = AgentRunsShowcase::standalone(variant);
    let width = if compact { 390 } else { 864 };
    let pad = theme.spacing.s6;
    if let Some(path) = snapshot {
        let mut host =
            HeadlessHost::new(view, theme, width, 1, 2., compact).with_padding(Insets::all(pad));
        let size = host.widget.measure(
            Constraints::loose(Size::new(width as f32 - pad * 2., f32::INFINITY)),
            &host.context(),
        );
        host.height = (size.height + pad * 2.).ceil() as u32;
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("Failed layout audit {findings:#?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("Agent runs", width, 800, theme);
    config.compact = compact;
    run_window(config, Scrollable::new(view))
}
